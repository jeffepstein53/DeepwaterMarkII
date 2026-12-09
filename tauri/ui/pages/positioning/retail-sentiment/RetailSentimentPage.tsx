// Positioning › Retail Sentiment (port of the Qt app's src/pages/positioning/RetailSentimentPage): Myfxbook community
// outlook as KPI cards and one row per instrument; a row click opens the instrument modal. Needs the user's Myfxbook
// account: login form in the page (password used once, never stored).
// Settings: positioning.retail.category, .sort, .custom (symbols), .customOnly.
// Hooks: DW_MYFXBOOK_FIXTURE (Rust), DW_RETAIL_OPEN=EURUSD, DW_RETAIL_HOVER=x,y, DW_RETAIL_SCROLL=px, DW_RETAIL_LOGIN=1.
import { useEffect, useId, useMemo, useRef, useState } from 'react'
import { useCanvas } from '../../../core/canvas'
import { useFingerMouse } from '../../../core/touch'
import { usePageActive, useEvent, useInterval, hook } from '../../../core/page'
import { useSetting } from '../../../core/settings'
import { map, alpha, mix, isDark, isDefault, onAccent, useThemeRevision } from '../../../core/theme'
import { num, whole } from '../../../core/format'
import { t, lang, locale } from '../../../core/i18n'
import { Tip } from '../../../kit/Tip'
import { retail, statusOf, type RetailState, type RetailSymbol } from '../../../api/positioning'
import { PkPage, TitleBar, Footer, Segmented, PopupMenu, useWidth, type MenuItem } from '../kit/kit'
import { F, text, measure, roundRect, statusBadge } from '../kit/draw'
import { RetailModal } from './RetailModal'
import { instruments } from '../../../core/quotes'
import { useLinked } from '../../../widgets/links'

const tp = (s: string, ...a: unknown[]) => t('positioning', s, ...a)
/** Qt %n plurals: the count for %n; English "(s)" resolved, French keeps its translated form. */
export function tpn(s: string, n: number, ...a: unknown[]) {
  let r = tp(s, ...a).split('%n').join(String(n))
  if (lang() === 'en') r = r.split('(s)').join(n === 1 ? '' : 's')
  return r
}
export const LONG_TXT = '#4fd4e8', SHORT_TXT = '#e26c6a'
const MAJORS = ['EURUSD', 'GBPUSD', 'USDJPY', 'USDCHF', 'USDCAD', 'AUDUSD', 'NZDUSD', 'EURGBP', 'EURJPY', 'EURCHF', 'EURAUD', 'EURCAD', 'EURNZD', 'GBPJPY', 'GBPCHF', 'GBPAUD',
  'AUDJPY', 'AUDNZD', 'AUDCAD', 'CADJPY', 'GBPCAD', 'GBPNZD', 'AUDCHF', 'NZDJPY', 'NZDCAD', 'NZDCHF', 'CADCHF', 'CHFJPY', 'XAUUSD', 'XAGUSD', 'BTCUSD', 'ETHUSD']
const GROUPS = ['FX', 'Commodities', 'Crypto', 'Indices', 'Other']
/** Myfxbook names of an instrument of the instruments list that Myfxbook names otherwise (the others: the same name). */
const ALIASES: Record<string, string[]> = {
  SPX: ['SPX500', 'US500'], NDX: ['NAS100', 'US100', 'USTEC'], DOW: ['US30'], DAX: ['GER30', 'GER40', 'DE30', 'DE40'], FTSE: ['UK100'],
  NIKKEI: ['JPN225', 'JP225'], WTI: ['WTIUSD', 'XTIUSD', 'USOIL'], BRENT: ['XBRUSD', 'BRENTUSD', 'UKOIL'], NATGAS: ['XNGUSD', 'NGAS'],
}
export const dmHm = (iso: string) => {
  const d = new Date(iso)
  const day = new Intl.DateTimeFormat(locale(), { day: 'numeric', month: 'short' }).format(d)
  const p = (n: number) => String(n).padStart(2, '0')
  return `${lang() === 'fr' ? day : day.split(' ').reverse().join(' ')} ${p(d.getHours())}:${p(d.getMinutes())}`
}

interface Kpi { n: number; cl: number; cs: number; mostLong: string; mostShort: string; mlp: number | null; msp: number | null; tracked: number | null; lean: number | null }
function Kpis({ k }: { k: Kpi }) {
  const ref = useCanvas((g, W, H) => {
    const cols = W >= 1180 ? 6 : W < 520 ? 2 : 3
    const gap = 7.5, w = (W - (cols - 1) * gap) / cols, KC = 82
    const lab = F.mono(10, 500), val = F.mono(24, 700), sub = F.mono(10, 500)
    const card = (i: number, accent: string | null, l: string, v: string | null, vc: string, s: string | null, sc: string) => {
      const x = (i % cols) * (w + gap), y = Math.floor(i / cols) * (KC + 7)
      g.fillStyle = map('#0c0601'); g.fillRect(x, y, w, KC)
      g.strokeStyle = map('#3a371f'); g.lineWidth = 1; g.strokeRect(x + 0.5, y + 0.5, w - 1, KC - 1)
      if (accent) { g.fillStyle = accent; g.fillRect(x, y, w, 1.5); g.fillStyle = alpha(mix(accent, map('#ffffff'), 0.4), 110); g.fillRect(x, y + 1.5, w, 1) }
      g.lineWidth = 1.2
      g.strokeStyle = map('#8c885b'); g.beginPath(); g.moveTo(x + 12, y + 4); g.lineTo(x + 3, y + 4); g.lineTo(x + 3, y + 13); g.stroke()
      g.strokeStyle = map('#5a5530'); g.beginPath(); g.moveTo(x + w - 12, y + KC - 4); g.lineTo(x + w - 3, y + KC - 4); g.lineTo(x + w - 3, y + KC - 13); g.stroke()
      g.textBaseline = 'alphabetic'; g.textAlign = 'left'
      g.font = lab; (g as any).letterSpacing = '2.2px'; g.fillStyle = map('#5f5d57'); g.fillText(l, x + 12, y + 19); (g as any).letterSpacing = '0px'
      if (v != null) {
        g.font = val
        if (isDark()) for (let q = 0; q < 8; q++) { g.fillStyle = alpha(vc, 14); g.fillText(v, x + 12 + 2 * Math.cos(q * 0.785), y + 49 + 2 * Math.sin(q * 0.785)) }
        g.fillStyle = vc; g.fillText(v, x + 12, y + 49)
      }
      if (s != null) { g.font = sub; (g as any).letterSpacing = '1.6px'; g.fillStyle = sc; g.fillText(s, x + 12, y + 67); (g as any).letterSpacing = '0px' }
      return [x, y]
    }
    const cy = map('#089aa4'), rd = map('#b24233'), ye = map('#ba9900'), sc = map('#56534c'), dash = '—'
    const of = k.n ? tp('OF %1 INSTRUMENTS', k.n) : tp('NO DATA')
    card(0, cy, tp('CROWDED LONG'), k.n ? String(k.cl) : dash, map(LONG_TXT), of, sc)
    card(1, rd, tp('CROWDED SHORT'), k.n ? String(k.cs) : dash, map(SHORT_TXT), of, sc)
    card(2, cy, tp('MOST CROWDED LONG'), k.n ? k.mostLong : dash, map(LONG_TXT), k.n ? tp('%1% LONG', whole(k.mlp)) : '', sc)
    card(3, rd, tp('MOST CROWDED SHORT'), k.n ? k.mostShort : dash, map(SHORT_TXT), k.n ? tp('%1% SHORT', whole(k.msp)) : '', sc)
    card(4, ye, tp('TRACKED POSITIONS'), k.tracked != null ? num(k.tracked, 0) : dash, map('#f9e291'), tp('MYFXBOOK COMMUNITY'), sc)
    const [x, y] = card(5, null, tp('CROWD LEAN'), null, '#fff', null, sc)
    const bx = x + 10, by = y + 45, bw = w - 22
    if (k.lean != null) {
      const lw = (bw * k.lean) / 100
      g.save(); roundRect(g, bx, by, bw, 6, 3); g.clip()
      g.fillStyle = map('#1fdbf2'); g.fillRect(bx, by, lw, 6); g.fillStyle = map('#ea5d60'); g.fillRect(bx + lw, by, bw - lw, 6); g.restore()
      g.font = sub; (g as any).letterSpacing = '1.6px'; g.textBaseline = 'alphabetic'
      g.fillStyle = map(LONG_TXT); g.textAlign = 'left'; g.fillText(`${whole(k.lean)}% LONG`, x + 10, y + 67)
      g.fillStyle = map(SHORT_TXT); g.textAlign = 'right'; g.fillText(`${whole(100 - k.lean)}% SHORT`, x + w - 12 + 1.6, y + 67); (g as any).letterSpacing = '0px'
    } else { g.fillStyle = map('#1e1b12'); roundRect(g, bx, by, bw, 6, 3); g.fill() }
    void H
  }, [k])
  useFingerMouse(ref, { pan: 'y' })   // a sideways finger drag slides the crosshair, a vertical swipe scrolls the page
  const tips = ['Instruments whose retail long share is 65 % or more (Myfxbook community outlook)', 'Instruments whose retail short share is 65 % or more', 'Highest long share', 'Highest short share',
    'Open positions tracked by the Myfxbook community outlook, all listed instruments', 'Crowd lean: long positions / all positions, over every listed instrument (computed by Deepwater)']
  const [tip, setTip] = useState('')
  return (
    <Tip text={tip}>
      <canvas ref={ref} className="pk-canvas" onMouseMove={(e) => {
        const r = e.currentTarget.getBoundingClientRect(), W = r.width, cols = W >= 1180 ? 6 : W < 520 ? 2 : 3
        const row = cols === 2 ? Math.floor((e.clientY - r.top) / 89) : e.clientY - r.top > 82 ? 1 : 0
        const i = Math.floor((e.clientX - r.left) / (W / cols)) + row * cols
        setTip(tp(tips[Math.max(0, Math.min(5, i))]))
      }} />
    </Tip>
  )
}

interface Item { group?: string; count?: number; s?: RetailSymbol; delta?: number | null; deltaTip?: string }
function cols(W: number) {
  if (W < 760) { const lng = W - 108; return { phone: true, bar: 92, lng, barW: Math.max(40, lng - 46 - 92), sht: -1, delta: -1, pos: -1, status: W - 11 } }
  if (W < 1200) { const barW = Math.min(263, Math.max(150, W * 0.2)), lng = 110 + barW + 75; return { phone: false, bar: 110, barW, lng, sht: lng + 80, delta: lng + 200, pos: lng + 320, status: W - 11 } }
  const f = W / 1600
  return { phone: false, bar: 214 * f, barW: 263 * Math.min(2, Math.max(1, f)), lng: 615 * f, sht: 773 * f, delta: 1035 * f, pos: 1278 * f, status: W - 11 }
}
const KROW = 35.7, KGROUP = 21
function itemsHeight(items: Item[]) { return items.reduce((a, x) => a + (x.group ? KGROUP + 3 : KROW), 0) + 4 }

function Table({ items, empty, onOpen, hover }: { items: Item[]; empty: string; onOpen: (s: string) => void; hover: number | null }) {
  const [hv, setHv] = useState(-1)
  const [tip, setTip] = useState('')
  const hi = hv >= 0 ? hv : hover ?? -1
  const indexAt = (y: number) => { let tt = 0; for (let i = 0; i < items.length; i++) { const h = items[i].group ? KGROUP + 3 : KROW; if (y >= tt && y < tt + h) return items[i].group ? -1 : i; tt += h } return -1 }
  const ref = useCanvas((g, W, H) => {
    if (!items.length) { text(g, empty, W / 2, (H - 200) / 2, F.mono(11), map('#7e7a70'), 'center'); return }
    const c = cols(W)
    let y = 0
    for (let i = 0; i < items.length; i++) {
      const it = items[i]
      if (it.group) {
        g.fillStyle = map('#140f03'); g.fillRect(0, y + 3, W, KGROUP)
        const gname = tp(it.group).toUpperCase()
        text(g, gname, 10, y + 3 + KGROUP / 2, F.mono(11, 700), map('#f2dc99'))
        text(g, '·  ' + it.count, 10 + measure(g, gname, F.mono(11, 700)) + 8, y + 3 + KGROUP / 2, F.mono(10), map('#474439'))
        y += KGROUP + 3; continue
      }
      const top = y, cy = y + KROW / 2
      y += KROW
      if (i === hi) { g.fillStyle = map('#1b1503'); g.fillRect(0, top, W, KROW) }
      g.fillStyle = map('#1e1a0d'); g.fillRect(0, top + KROW - 1, W, 1)
      const s = it.s!
      text(g, s.display, 10, cy, F.mono(13, 700), map('#fdfefa'), 'left', 0.4)
      const L = Math.max(0, Math.min(100, s.longPct ?? 0)), bw = c.barW, lw = (bw * L) / 100
      g.save(); roundRect(g, c.bar, cy - 4.5, bw, 9, 4.5); g.clip()
      const gl = g.createLinearGradient(c.bar, 0, c.bar + lw, 0); gl.addColorStop(0, map('#1f9caa')); gl.addColorStop(1, map('#1ed0e1')); g.fillStyle = gl; g.fillRect(c.bar, cy - 4.5, lw, 9)
      const gs = g.createLinearGradient(c.bar + lw, 0, c.bar + bw, 0); gs.addColorStop(0, map('#e26256')); gs.addColorStop(1, map('#ad4a41')); g.fillStyle = gs; g.fillRect(c.bar + lw, cy - 4.5, bw - lw, 9)
      g.restore()
      const pctS = (v: number | null) => (v != null ? `${whole(v)}%` : '—')
      text(g, pctS(s.longPct), c.lng, cy, F.mono(13, 700), map(LONG_TXT), 'right', 0.4)
      if (c.phone) { statusBadge(g, c.status, cy, statusOf(s.longPct), 16); continue }
      text(g, pctS(s.shortPct), c.sht, cy, F.mono(13, 700), map(SHORT_TXT), 'right', 0.4)
      const sm = F.mono(12, 500)
      if (it.delta == null) text(g, '—', c.delta, cy, sm, map('#4a4740'), 'right')
      else if (it.delta === 0) text(g, tp('flat'), c.delta, cy, sm, map('#797871'), 'right')
      else {
        const up = it.delta > 0, lab = tp('%1pt', Math.abs(Math.trunc(it.delta))), col = map(up ? LONG_TXT : SHORT_TXT)
        text(g, lab, c.delta, cy, sm, col, 'right')
        const ax = c.delta - measure(g, lab, sm) - 9
        g.strokeStyle = col; g.lineWidth = 1.1; g.beginPath()
        if (up) { g.moveTo(ax, cy + 3); g.lineTo(ax + 5, cy - 2); g.lineTo(ax + 2, cy - 2); g.moveTo(ax + 5, cy - 2); g.lineTo(ax + 5, cy + 1) }
        else { g.moveTo(ax, cy - 3); g.lineTo(ax + 5, cy + 2); g.lineTo(ax + 2, cy + 2); g.moveTo(ax + 5, cy + 2); g.lineTo(ax + 5, cy - 1) }
        g.stroke()
      }
      text(g, num(s.totalPositions, 0), c.pos, cy, F.mono(13, 400), map('#7e7e76'), 'right', 0.3)
      statusBadge(g, c.status, cy, statusOf(s.longPct), 16)
    }
  }, [items, hi, empty])
  return (
    <Tip text={tip}>
      <canvas ref={ref} className="pk-canvas" style={{ cursor: hv >= 0 ? 'pointer' : 'default' }}
        onMouseMove={(e) => {
          const r = e.currentTarget.getBoundingClientRect(), x = e.clientX - r.left, i = indexAt(e.clientY - r.top)
          setHv(i)
          const c = cols(r.width)
          setTip(i >= 0 && !c.phone && x > c.delta - 120 && x < c.delta + 10 ? items[i].deltaTip ?? '' : '')
        }}
        onMouseLeave={() => { setHv(-1); setTip('') }}
        onClick={(e) => { const r = e.currentTarget.getBoundingClientRect(), i = indexAt(e.clientY - r.top); if (i >= 0) onOpen(items[i].s!.name) }} />
    </Tip>
  )
}

/** line: the rule under the labels, covered by the table's scroll area on a desktop (Qt draws it under the list). */
function HeaderRow({ line }: { line: boolean }) {
  const ref = useCanvas((g, W) => {
    const c = cols(W), f = F.mono(11, 700), col = map('#eadb9f')
    text(g, tp('SYMBOL'), 10, 8, f, col, 'left', 1.2); text(g, tp('POSITIONING'), c.bar, 8, f, col, 'left', 1.2)
    text(g, tp('LONG'), c.lng, 8, f, col, 'right', 1.2)
    if (!c.phone) { text(g, tp('SHORT'), c.sht, 8, f, col, 'right', 1.2); text(g, tp('24H Δ LONG'), c.delta, 8, f, col, 'right', 1.2); text(g, tp('POSITIONS'), c.pos, 8, f, col, 'right', 1.2) }
    text(g, tp('STATUS'), c.status, 8, f, col, 'right', 1.2)
    if (line) { g.fillStyle = map('#363722'); g.fillRect(0, 23, W, 1) }
  }, [line])
  return <canvas ref={ref} className="pk-canvas" />
}

function Login({ st, onClose, compact, phone, width }: { st: RetailState | undefined; onClose: () => void; compact: boolean; phone: boolean; width: number }) {
  const [email, setEmail] = useState('')
  const pwRef = useRef<HTMLInputElement>(null)
  const emailRef = useRef<HTMLInputElement>(null)
  useEffect(() => { if (st?.email && !email) setEmail(st.email) }, [st?.email])
  useEffect(() => { (email ? pwRef : emailRef).current?.focus() }, [])
  const connect = () => {
    const pw = pwRef.current?.value ?? ''
    if (pwRef.current) pwRef.current.value = ''   // the password lives only for this call
    retail.login(email, pw).catch(console.error)
  }
  const state = st?.state
  const status = state === 'loggingIn' ? tp('Connecting…') : st?.message ?? ''
  const noData = !st?.time
  const fieldH = phone ? 36 : undefined
  const fs: React.CSSProperties = { height: fieldH, padding: '6px 9px', font: '12px var(--mono)' }
  const btn: React.CSSProperties = { background: map('#ffd706'), color: isDefault() ? '#0c0601' : onAccent(), border: 'none', borderRadius: 2, padding: '7px 18px', font: '700 11px var(--mono)', letterSpacing: 1, cursor: 'pointer', minHeight: fieldH, opacity: state === 'loggingIn' ? 0.5 : 1 }
  const cancel: React.CSSProperties = { background: 'transparent', color: map('#7d7a74'), border: `1px solid ${map('#272215')}`, borderRadius: 2, padding: '6px 14px', font: '11px var(--mono)', cursor: 'pointer', minHeight: fieldH }
  const fields = (
    <>
      <input ref={emailRef} className="pk-input" style={{ ...fs, flex: compact ? 1 : undefined }} placeholder={tp('Myfxbook email')} value={email} onChange={(e) => setEmail(e.target.value)} />
      <input ref={pwRef} className="pk-input" style={{ ...fs, flex: compact ? 1 : undefined }} type="password" placeholder={tp('Password')} onKeyDown={(e) => { if (e.key === 'Enter') connect() }} />
    </>
  )
  const buttons = (
    <>
      <button style={btn} disabled={state === 'loggingIn'} onClick={connect}>{tp('CONNECT')}</button>
      {!noData ? <button style={cancel} onClick={onClose}>{tp('CLOSE')}</button> : null}
    </>
  )
  return (
    <div style={{ width, ...(compact ? {} : { minHeight: phone ? undefined : 300 }), background: map('#0c0601'), border: `1px solid ${map('#3a371f')}`, boxShadow: `inset 0 2px 0 ${map('#ba9900')}`,
      padding: '24px 26px 20px', display: 'flex', flexDirection: 'column', gap: 10, boxSizing: 'border-box' }}>
      <div style={{ font: '700 11px var(--mono)', letterSpacing: 3, color: map('#f2dc99') }}>{tp('CONNECT MYFXBOOK')}</div>
      <div style={{ font: '12px var(--sans)', color: map('#9e9990') }}>{tp('Retail positioning comes from the Myfxbook community outlook, which is only available with your own Myfxbook account.')}</div>
      {compact ? <div style={{ display: 'flex', gap: 10 }}>{fields}{buttons}</div> : <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>{fields}</div>}
      <div style={{ display: 'flex', gap: 10, alignItems: 'center' }}>
        {compact ? null : buttons}
        {status || !compact ? <span style={{ font: '11px var(--mono)', color: state === 'error' || state === 'expired' ? map('#e26c6a') : map('#9e9990'), flex: 1 }}>{status}</span> : null}
      </div>
      <div style={{ font: '10px var(--sans)', color: map('#5e5b53') }}>{tp('Your password is sent once to Myfxbook (HTTPS) to open a session and is never stored. Deepwater keeps only the session token, cleared when you log out or when it expires. The outlook is requested at most once every 30 minutes and every answer is recorded on this computer for the 24 h changes and history.')}</div>
    </div>
  )
}

export default function RetailSentimentPage() {
  useThemeRevision()
  const active = usePageActive()
  const owner = 'retail-page#' + useId()
  const [st, setSt] = useState<RetailState | undefined>()
  const refresh = () => retail.state().then(setSt).catch(console.error)
  useEffect(() => { refresh() }, [])
  useEvent('retail', refresh)
  useEffect(() => { retail.setActive(owner, active).catch(() => {}); return () => { retail.setActive(owner, false).catch(() => {}) } }, [active])
  useInterval(refresh, 30_000)   // the "next update" time of the connection badge
  const [cat, setCat] = useSetting<number>('positioning.retail.category', 0)
  const [sort, setSort] = useSetting<number>('positioning.retail.sort', 0)
  const [custom, setCustom] = useSetting<string[]>('positioning.retail.custom', [])
  const [customOnly, setCustomOnly] = useSetting<boolean>('positioning.retail.customOnly', false)
  const [filter, setFilter] = useState('')
  const [forceLogin, setForceLogin] = useState(hook('DW_RETAIL_LOGIN') === '1')
  const [loginOpen, setLoginOpen] = useState(false)
  const [modal, setModal] = useState<string | null>(null)
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null)
  // on a custom tab, linked by instrument (widgets/links.ts): the instrument of the modal. One received opens its modal
  // when Myfxbook lists it (else turned down: the widget stays as it is; one received before the outlook is read waits
  // for it); the row clicked opens its modal and is sent as the instruments list names it.
  const [known, setKnown] = useState<Set<string>>(new Set())
  useEffect(() => { instruments().then((l) => setKnown(new Set(l.map((i) => i.symbol)))).catch(() => {}) }, [])
  const nameOf = (sym: string) => {
    const want = [sym, ...(ALIASES[sym] ?? [])]
    for (const w of want) { const x = st?.symbols.find((y) => y.name.toUpperCase() === w); if (x) return x.name }
    return ''
  }
  const symOf = (name: string) => {
    const n = name.toUpperCase()
    if (known.has(n)) return n
    return Object.keys(ALIASES).find((k) => ALIASES[k].includes(n) && known.has(k)) ?? ''
  }
  const loaded = !!st && known.size > 0
  const waiting = useRef('')
  const [, openLinked] = useLinked('instrument', [modal ? symOf(modal) : '', (sym: string) => { const n = nameOf(sym); if (n) setModal(n); else if (!loaded) waiting.current = sym }],
    (sym) => (!loaded || nameOf(sym) ? sym : null))
  useEffect(() => {
    if (!loaded || !waiting.current) return
    const n = nameOf(waiting.current)
    waiting.current = ''
    if (n) setModal(n)
  }, [loaded, st])
  const openRow = (name: string) => { const sym = symOf(name); if (sym && nameOf(sym) === name) openLinked(sym); else setModal(name) }
  const [rootRef, W, H] = useWidth<HTMLDivElement>()
  const phone = (W > 0 && W < 760) || (H > 0 && H < 420)
  const narrow = W > 0 && W < 760
  const state = st?.state
  const noData = !st?.time
  const showLogin = (state !== 'connected' || forceLogin) && (noData || forceLogin || loginOpen) || (loginOpen && state !== 'connected')
  useEffect(() => { if (state === 'connected' && !forceLogin) setLoginOpen(false) }, [state])

  const kpi = useMemo<Kpi>(() => {
    const k: Kpi = { n: 0, cl: 0, cs: 0, mostLong: '', mostShort: '', mlp: null, msp: null, tracked: null, lean: null }
    let longPos = 0, allPos = 0
    for (const s of st?.symbols ?? []) {
      k.n++
      const x = statusOf(s.longPct)
      if (x === 'CrowdedLong') k.cl++
      if (x === 'CrowdedShort') k.cs++
      if (s.longPct != null && (k.mlp == null || s.longPct > k.mlp)) { k.mlp = s.longPct; k.mostLong = s.display }
      if (s.shortPct != null && (k.msp == null || s.shortPct > k.msp)) { k.msp = s.shortPct; k.mostShort = s.display }
      if (s.totalPositions != null) { allPos += s.totalPositions; longPos += s.longPositions ?? 0 }
    }
    if (allPos > 0) { k.tracked = allPos; k.lean = (longPos / allPos) * 100 }
    return k
  }, [st])
  const items = useMemo<Item[]>(() => {
    const f = filter.trim().toUpperCase().split('/').join('')
    const groups = new Map<string, Item[]>()
    for (const s of st?.symbols ?? []) {
      if (cat === 1 && s.group !== 'FX') continue
      if (cat === 2 && s.group !== 'Commodities') continue
      if (cat === 3 && s.group !== 'Crypto') continue
      if (f && !s.name.includes(f)) continue
      if (customOnly && !custom.includes(s.name)) continue
      const it: Item = { s, delta: null }
      const old = s.longPct != null ? st!.dayAgo[s.name] : undefined
      if (old && old.longPct != null) {
        it.delta = Math.round(s.longPct!) - Math.round(old.longPct)
        it.deltaTip = tp('Long %1% now vs %2% on %3 (this app\'s recording)', whole(s.longPct), whole(old.longPct), dmHm(old.time))
      } else it.deltaTip = tp('Needs a recording from about 24 h ago (± 3 h): the app records every Myfxbook answer while it runs.')
      if (!groups.has(s.group)) groups.set(s.group, [])
      groups.get(s.group)!.push(it)
    }
    const desc = (x: number | null | undefined, y: number | null | undefined) => {
      const fx = x != null && Number.isFinite(x), fy = y != null && Number.isFinite(y)
      return fx !== fy ? (fx ? -1 : 1) : fx && fy ? y! - x! : 0
    }
    const out: Item[] = []
    for (const gname of GROUPS) {
      const list = groups.get(gname)
      if (!list?.length) continue
      list.sort((a, b) => {
        const sa = a.s!, sb = b.s!
        if (sort === 1) return desc(sa.longPct == null ? null : Math.abs(sa.longPct - 50), sb.longPct == null ? null : Math.abs(sb.longPct - 50))
        if (sort === 2) return desc(sa.totalPositions, sb.totalPositions)
        if (sort === 3) return sa.name < sb.name ? -1 : sa.name > sb.name ? 1 : 0
        const ia = MAJORS.indexOf(sa.name), ib = MAJORS.indexOf(sb.name)
        if (ia !== ib) return (ia < 0 ? 1000 : ia) - (ib < 0 ? 1000 : ib)
        return sa.name < sb.name ? -1 : sa.name > sb.name ? 1 : 0
      })
      out.push({ group: gname, count: list.length }, ...list)
    }
    return out
  }, [st, cat, sort, filter, custom, customOnly])

  // connection badge
  const next = st ? new Date(st.nextAllowed) : null
  const hhmm = next ? `${String(next.getHours()).padStart(2, '0')}:${String(next.getMinutes()).padStart(2, '0')}` : ''
  const connText = state === 'connected' ? (st?.fixture ? 'MYFXBOOK · TEST FIXTURE' : tp('MYFXBOOK · NEXT UPDATE %1 · LOG OUT', hhmm))
    : state === 'loggingIn' ? tp('MYFXBOOK · CONNECTING…') : state === 'expired' ? tp('MYFXBOOK SESSION EXPIRED · CONNECT') : tp('MYFXBOOK NOT CONNECTED · CONNECT')
  const [connHover, setConnHover] = useState(false)
  const conn = (
    <button onClick={() => { if (state === 'connected' && !st?.fixture) retail.logout(); else { setLoginOpen(true); setForceLogin(false) } }}
      onMouseEnter={() => setConnHover(true)} onMouseLeave={() => setConnHover(false)}
      style={{ height: narrow ? 32 : 20, display: 'inline-flex', alignItems: 'center', gap: 6, padding: '0 8px 0 6px', cursor: 'pointer', borderRadius: 2,
        border: `1px solid ${connHover ? map('#6a5c22') : map('#342e18')}`, background: map('#140f05'), font: '500 9px var(--mono)', letterSpacing: 1, color: connHover ? map('#f2e2a0') : map('#b8ae8a') }}>
      <i style={{ width: 4.8, height: 4.8, borderRadius: '50%', background: state === 'connected' ? map('#4fd4e8') : map('#8a846a') }} />{connText}
    </button>
  )
  // footer
  let footTime = '—', badge = tp('NO DATA'), badgeKind: 'delayed' | 'muted' = 'muted', badgeTip = tp('Connect your Myfxbook account to load the community outlook'), note = ''
  if (!noData) {
    const tt = new Date(st!.time!), p = (n: number) => String(n).padStart(2, '0')
    footTime = `${p(tt.getHours())}:${p(tt.getMinutes())}:${p(tt.getSeconds())}`
    if (st!.fixture) { badge = 'TEST FIXTURE'; badgeTip = 'DW_MYFXBOOK_FIXTURE: recorded test answer, not market data' }
    else { badge = tp('DELAYED'); badgeKind = 'delayed'; badgeTip = tp('Myfxbook community outlook, requested at most every 30 minutes') }
    const first = st!.firstRecording ?? st!.time!
    if ((new Date(st!.time!).getTime() - new Date(first).getTime()) / 1000 < 20 * 3600)
      note = tpn('%n snapshot(s) recorded since %1 · 24 h changes appear after one day of recordings', st!.recordings, dmHm(first))
  }
  if (st?.message && state === 'connected') note += (note ? ' · ' : '') + st.message
  // custom list menu
  const menuItems: MenuItem[] = [
    { label: tp('Show my custom list only'), checked: customOnly, onPick: () => setCustomOnly(!customOnly) },
    { label: '', separator: true },
    ...((st?.symbols ?? []).length ? (st?.symbols ?? []).map((s) => ({ label: s.display, checked: custom.includes(s.name),
      onPick: () => setCustom(custom.includes(s.name) ? custom.filter((x) => x !== s.name) : [...custom, s.name]) })) : [{ label: tp('(no instruments yet)'), disabled: true }]),
  ]
  // hooks
  const tableHook = useRef<number | null>(null)
  const [hookRow, setHookRow] = useState<number | null>(null)
  const [modalHook, setModalHook] = useState<{ x: number; y: number; scroll: number } | null>(null)
  useEffect(() => {
    if (!st?.time || tableHook.current != null) return
    tableHook.current = 1
    const open = hook('DW_RETAIL_OPEN'), hv = hook('DW_RETAIL_HOVER'), sc = hook('DW_RETAIL_SCROLL')
    if (!open && !hv) return
    setTimeout(() => {
      if (open) setModal(open.toUpperCase())
      const xy = (hv || '').split(',').map(Number)
      if (open) { setModalHook({ x: xy[0] ?? -1, y: xy[1] ?? -1, scroll: Number(sc || 0) }); return }
      if (xy.length === 2) {
        const kh = W >= 1180 ? 82 : W < 520 ? 3 * 82 + 14 : 2 * 82 + 7
        let y = xy[1] - 36 - (199 + kh - 82)
        let i = 0, tt = 0
        for (; i < items.length; i++) { const h = items[i].group ? KGROUP + 3 : KROW; if (y >= tt && y < tt + h) break; tt += h }
        setHookRow(i < items.length && !items[i].group ? i : null)
        void y
      }
    }, open ? 300 : 800)
  }, [st?.time])

  const cw = 138
  const kh = W >= 1180 ? 82 : W < 520 ? 3 * 82 + 14 : 2 * 82 + 7
  const dy = kh - 82
  const segStyle = { font: '500 12px var(--mono)', spacing: 0.25, pad: 8, itemH: phone ? 28 : 20, inset: 1.5 }
  const customBtn = (
    <button className={`pk-btn${customOnly ? ' on' : ''}`} style={{ width: phone ? 82 : 73, height: phone ? 34 : 26, padding: '0 8px' }}
      onClick={(e) => { const r = e.currentTarget.getBoundingClientRect(); setMenu({ x: r.left, y: r.bottom + 2 }) }}>
      <svg width="9" height="9" viewBox="0 0 9 9"><path d="M0 1.5H8M0 5H8M0 8.5H8" stroke="currentColor" fill="none" /></svg>{tp('Custom')}
    </button>
  )
  const filterBox = (
    <div style={{ position: 'relative', width: '100%', height: '100%' }}>
      <svg width="12" height="12" style={{ position: 'absolute', left: 7, top: '50%', marginTop: -6 }}><circle cx="5" cy="5" r="3.6" fill="none" stroke={map('#6a665c')} strokeWidth="1.2" /><path d="M7.7 7.7L10.5 10.5" stroke={map('#6a665c')} strokeWidth="1.2" /></svg>
      <input className="pk-input" placeholder={tp('Filter…')} value={filter} onChange={(e) => setFilter(e.target.value)} style={{ width: '100%', height: '100%', padding: '0 6px 0 22px' }} />
    </div>
  )
  const catSeg = <Segmented items={[tp('All'), tp('FX'), tp('Commodities'), tp('Crypto')]} current={cat} onChange={setCat} {...segStyle} />
  const sortSeg = <Segmented items={[tp('Majors first'), tp('Most extreme'), tp('Most active'), tp('A-Z')]} current={sort} onChange={setSort} {...segStyle} />
  const tableH = itemsHeight(items)
  const loginW = showLogin ? (narrow ? W - 20 : 500) : 0
  const listTop = 199 + dy
  const compactLogin = !narrow && (phone || H - listTop - 26 < 316)
  const login = showLogin ? (
    <div style={{ position: 'absolute', zIndex: 5, ...(narrow ? { left: 10, top: 46 } : compactLogin ? { left: '50%', transform: 'translateX(-50%)', top: phone ? 42 : Math.max(40, Math.min(listTop + 10, H - 26 - 8 - 130)) }
      : { left: (W - 500) / 2, top: Math.max(40, Math.min(listTop + Math.min(90, (H - listTop - 26 - 300) / 2), H - 26 - 8 - 300)) }) }}>
      <Login st={st} onClose={() => { setForceLogin(false); setLoginOpen(false) }} compact={compactLogin} phone={narrow} width={compactLogin ? Math.min(W - 40, 860) : loginW} />
    </div>
  ) : null
  return (
    <PkPage>
      <div ref={rootRef} style={{ position: 'absolute', inset: 0, display: 'flex', flexDirection: 'column' }}>
        {narrow ? null : <TitleBar icon="users" title={tp('RETAIL POSITIONING — CROWD SURVEILLANCE')} pulse right={conn} />}
        {phone ? (
          <div className="pk-scroll" style={{ position: 'relative' }}>
            <div style={{ padding: '8px 10px 0' }}>
              {narrow ? <div style={{ marginBottom: 8 }}>{conn}</div> : null}
              <div style={{ height: kh }}><Kpis k={kpi} /></div>
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginTop: 8, alignItems: 'center' }}>
                <div style={{ flex: '1 1 122px', height: 34 }}>{filterBox}</div>{customBtn}
                <div style={{ flexBasis: '100%' }} />{catSeg}<div style={{ flexBasis: '100%' }} />{sortSeg}
              </div>
            </div>
            <div style={{ height: 26, marginTop: 12 }}><HeaderRow line /></div>
            <div style={{ height: Math.max(tableH, 200), marginTop: -3 }}><Table items={items} empty={noData ? '' : tp('No instrument matches the filter.')} onOpen={openRow} hover={hookRow} /></div>
          </div>
        ) : (
          <div style={{ position: 'relative', flex: 1, minHeight: 0 }}>
            <div style={{ position: 'absolute', left: 10, top: 11, right: 10, height: kh }}><Kpis k={kpi} /></div>
            <div style={{ position: 'absolute', left: 10, top: 100 + dy, width: 122, height: 26 }}>{filterBox}</div>
            <div style={{ position: 'absolute', left: cw, top: 100 + dy, height: 26, display: 'flex', gap: 5 }}>{catSeg}{customBtn}</div>
            <div style={{ position: 'absolute', right: 10, top: 100 + dy, height: 26 }}>{sortSeg}</div>
            <div style={{ position: 'absolute', left: 0, right: 0, top: 142 + dy, height: 26 }}><HeaderRow line={false} /></div>
            <div className="pk-scroll" style={{ position: 'absolute', left: 0, right: 0, top: 165 + dy, bottom: 0 }}>
              <div style={{ height: Math.max(tableH, 10) }}><Table items={items} empty={noData ? '' : tp('No instrument matches the filter.')} onOpen={openRow} hover={hookRow} /></div>
            </div>
          </div>
        )}
        <Footer time={footTime} note={note} badge={badge} kind={badgeKind} tip={badgeTip} />
        {login}
        {menu ? <PopupMenu x={menu.x} y={menu.y} items={menuItems} onClose={() => setMenu(null)} /> : null}
        {modal && st?.symbols.find((s) => s.name === modal) ? <RetailModal symbol={modal} st={st} onClose={() => setModal(null)} hookAt={modalHook} /> : null}
      </div>
    </PkPage>
  )
}
