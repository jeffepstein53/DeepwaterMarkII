// The Overview's panels as widgets (ui/widgets/registry): the Overview page places them with its own layout
// (OverviewPage.tsx), a custom tab where the user put them (widgets/CustomPage.tsx). Each loads its own data, and pauses
// with its page. Market tape with session clocks, Squawk wire (EN/FR), Risk Sentiment, Currency Strength, Central Banks,
// rotating globe and Asset Registry. Data: wire.* (dw-news), translate.*, risk.index (dw-positioning), centralbanks.* and
// macro.* (dw-economy), fxStrength.* and sessions.* (dw-global), live quotes.
// Hooks: DW_STRENGTH_HOVER=x,y (crosshair at panel coords), DW_STRENGTH_ZOOM=n (wheel steps, + = in).
import { useEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import '../global.css'
import { t, lang } from '../../../core/i18n'
import { useThemeRevision } from '../../../core/theme'
import { get, set } from '../../../core/settings'
import { dash } from '../../../core/format'
import { useAnimationFrame, useEvent, useInterval, usePageActive, hook } from '../../../core/page'
import { useQuotes, instruments, type Instrument } from '../../../core/quotes'
import { wireItems, wireStatus, wireSetActive, type WireItem, type WireStatus } from '../../../api/wire'
import { translateTexts, translateState, type TranslateState } from '../../../api/news'
import { risk as riskApi, type RiskData } from '../../../api/positioning'
import { banksList, banksSetActive, type Bank } from '../../../api/centralbanks'
import { checksList } from '../../../api/rates'
import { economies, watchlist as watchlistApi, toggleWatch, type Group } from '../../../api/macro'
import { fxStrength, applyQuotes, userZone, TIMEFRAMES, TIMEFRAME_REFRESH_SEC } from '../../../api/global'
import { landDots, DotGlobe } from '../../economy/macro/dotglobe'
import { useWidgetOwner, type WidgetProps } from '../../../widgets/registry'
import { Painted, useFontRev } from '../Painted'
import { rect, inR, measureCtx, cursorOn, type R } from '../look'
import { fmtAt } from '../time'
import { useSessionList, useSessionState, nowMs } from '../sessions'
import { buildStrip, paintTape, TAPE, TAPE_SPEED } from './tape'
import { SquawkGeo, paintSquawk, buildWire, paintWire, WIRE_SPEED, type SquawkItem, type SquawkFeed, type SquawkHover } from './squawk'
import { paintRisk, riskInfoRect, type RiskReading } from './risk'
import { paintBanks, banksTip, initialBanks, paintRegistry, RegistryGeo, REGIONS, type Banks, type Registry } from './banks'
import { StrengthView } from './strength'
import { paintGlobe } from './globe'

const SETTING_FR = 'global.overview.squawkFr', SETTING_TAB = 'global.overview.squawkTab', SETTING_REGION = 'global.overview.registryRegion', SETTING_TF = 'global.overview.strengthTf'
const TF_VALUES = ['5m', '15m', '1H', '4H', 'D', 'W']
const GROUPS: Group[] = ['G20', 'America', 'Europe', 'Africa', 'Asia', 'Oceania', 'Watch']
const box = (w: number, h: number) => rect(0, 0, w, h)

/** The FX sessions and which are open now (the tape's clocks, the globe). */
function useSessionsOpen() {
  const { list: sess, ready } = useSessionList()
  const { state: sst } = useSessionState(ready)
  const open = useMemo(() => sess.map((_, i) => !!sst?.sessions[i]?.open), [sess, sst])
  return { sess, ready, sst, open }
}

// ------------------------------------------------------------------------------------------------ data
function useSquawkData(owner: string, active: boolean, fr: boolean) {
  const [items, setItems] = useState<WireItem[]>([])
  const [status, setStatus] = useState<WireStatus | null>(null)
  const [inst, setInst] = useState<Map<string, Instrument>>(new Map())
  const [frMap, setFrMap] = useState<Map<string, string>>(new Map())
  const [tr, setTr] = useState<TranslateState | null>(null)
  const asked = useRef(new Set<string>())
  const busy = useRef(false), again = useRef(false)
  useEffect(() => { instruments().then((l) => setInst(new Map(l.map((i) => [i.symbol, i])))).catch(() => {}) }, [])
  useEffect(() => { wireSetActive(owner, active).catch(() => {}) }, [owner, active])
  useEffect(() => () => { wireSetActive(owner, false).catch(() => {}) }, [owner])
  const load = () => {
    if (busy.current) { again.current = true; return }
    busy.current = true
    Promise.all([wireItems('All'), wireStatus()]).then(([i, s]) => { setItems(i); setStatus(s) }).catch(() => {})
      .finally(() => { busy.current = false; if (again.current) { again.current = false; load() } })
  }
  // hidden: nothing is pushed; coming back catches up
  useEffect(() => { if (active) load() }, [active])
  useEvent('wire', () => { if (active) load() })
  useEffect(() => { translateState().then(setTr).catch(() => {}) }, [fr])
  // EN → FR of the current headlines (movers are built from numbers); a failed chunk is asked again at the next change
  useEffect(() => {
    if (!fr || !active) return
    const current = new Set(items.filter((x) => x.kind !== 'Mover').map((x) => x.text))
    for (const k of [...asked.current]) if (!current.has(k)) asked.current.delete(k)
    const texts = [...current].filter((x) => !frMap.has(x) && !asked.current.has(x))
    if (!texts.length) return
    for (let k = 0; k < texts.length; k += 50) {
      const chunk = texts.slice(k, k + 50)
      chunk.forEach((x) => asked.current.add(x))
      translateTexts(chunk, 'fr').then((out) => {
        let any = false
        const add: [string, string][] = []
        chunk.forEach((x, i) => { if (out[i] && out[i] !== x) { add.push([x, out[i]]); any = true } })
        if (!any) chunk.forEach((x) => asked.current.delete(x))
        else setFrMap((m) => { const n = new Map([...m].filter(([k2]) => current.has(k2))); add.forEach(([a, b]) => n.set(a, b)); return n })
      }).catch(() => chunk.forEach((x) => asked.current.delete(x)))
    }
  }, [fr, active, items])
  const feed: SquawkFeed = useMemo(() => {
    const out: SquawkItem[] = items.map((it) => {
      const kind = it.kind === 'Mover' ? 1 : it.kind === 'Release' ? 2 : 0
      const s: SquawkItem = { kind, t: it.t || Date.parse(it.time), text: it.text, textFr: '', name: '', changePct: null, price: null, priceDecimals: 2, id: it.id }
      if (kind === 1) {
        const i = inst.get(it.symbol)
        s.name = i ? i.name : it.symbol; s.changePct = it.changePct; s.price = it.price; s.priceDecimals = i ? Math.min(i.decimals, 4) : 2
      } else if (fr) s.textFr = frMap.get(it.text) ?? ''
      return s
    })
    let newest: number | null = out.find((x) => x.kind === 0)?.t ?? null
    if (newest == null && out.length) newest = out[0].t
    const errs = status?.feedErrors ?? []
    const note = [t('global', 'Wire: FinancialJuice, investingLive, Fed, ECB, BoE press RSS; price moves computed by Deepwater from Yahoo quotes; releases from the economic calendar.')]
    if (status && !status.releasesConnected) note.push(t('global', 'Releases: calendar connecting.'))
    if (status?.lastFetch) note.push(t('global', 'Last fetch %1.', fmtAt(Date.parse(status.lastFetch), 'HH:mm:ss')))
    if (errs.length) note.push(errs.join('\n'))
    const translateNote = tr?.usable ? t('global', 'Translator connected.') : fr ? tr?.text ?? '' : t('global', 'Click to show the headlines in French.')
    return {
      items: out, newest, live: !!status?.lastFetch,
      status: out.length ? '' : errs.length ? t('global', 'WIRE UNREACHABLE') : t('global', 'CONNECTING TO THE WIRE…'),
      sourceNote: note.join('\n'), translateNote,
    }
  }, [items, status, inst, frMap, fr, tr])
  return feed
}

function riskReading(d: RiskData | null, err: string): RiskReading {
  const r: RiskReading = { value: null, weekAgo: null, monthAgo: null, history: [], method: '', status: '' }
  if (d && d.value != null && Number.isFinite(d.value)) {
    r.value = d.value; r.weekAgo = d.weekAgo; r.monthAgo = d.monthAgo
    d.dates.forEach((dt, i) => { const v = d.composite[i]; if (v != null && Number.isFinite(v)) r.history.push([dt.slice(0, 10), v]) })
    const m = [t('global', 'Risk appetite 0–100, computed by Deepwater from Yahoo Finance daily closes: the average percentile (vs the previous 252 trading days) of %1 of 7 components.', d.available)]
    for (const c of d.components) m.push(`· ${t('positioning', c.name)}: ${c.rawText || dash()} → ${c.percentile != null ? Math.round(c.percentile) : dash()}`)
    if (d.updated) m.push(t('global', 'Inputs fetched %1.', fmtAt(Date.parse(d.updated), 'dd MMM HH:mm')))
    r.method = m.join('\n')
  } else {
    const e = d?.error || err
    r.status = e ? t('global', 'NO DATA') : t('global', 'CONNECTING…')
    if (e) r.method = t('global', 'Risk index unavailable: %1', e)
  }
  return r
}

function banksRows(list: Bank[], tips: Map<string, string>): Banks {
  const out: Banks = { rows: [], status: '' }
  let any = false
  for (const key of ['FED', 'ECB', 'BOE', 'BOJ', 'RBA', 'RBNZ', 'BOC', 'SNB']) {
    const b = list.find((x) => x.id === key)
    if (!b) continue
    const rate = b.rate != null && Number.isFinite(b.rate) ? b.rate : null
    any ||= rate != null
    const rs: string[] = []
    if (b.rateText) rs.push(b.name + ': ' + b.rateText)
    if (b.rateSource) rs.push(b.rateSource)
    if (b.rateNote) rs.push(b.rateNote)
    const o = b.nextOdds
    let cut: number | null = null, hold: number | null = null, hike: number | null = null, oddsSource: string
    if (b.priced && o?.valid) {
      cut = o.cut != null ? o.cut * 100 : null; hold = o.hold != null ? o.hold * 100 : null; hike = o.hike != null ? o.hike * 100 : null
      oddsSource = t('global', 'Next meeting odds %1', b.pricingSource) +
        (b.pricedDay ? '' : b.pricedAt ? ' (' + fmtAt(Date.parse(b.pricedAt), 'dd MMM HH:mm') + ')' : '') + (b.pricingNote ? '\n' + b.pricingNote : '')
      const tip = tips.get(b.currency)
      if (tip) oddsSource += '\n' + tip
    } else oddsSource = b.pricingNote || t('global', 'No free market pricing for %1 yet.', b.shownCode)
    out.rows.push({ name: b.shownCode, currency: b.currency, flag: b.iso2 === 'ez' ? 'eu' : b.iso2, rate, nextMeeting: b.nextMeeting?.decision ?? null, cut, hold, hike, oddsSource, rateSource: rs.join('\n') })
  }
  if (!any) out.status = t('global', 'CONNECTING…')
  return out.rows.length ? out : initialBanks()
}

// ------------------------------------------------------------------------------------------------ widgets
/** The market tape: scrolling quotes (37 px/s) and the four session clocks. */
export function TapeWidget({ w, h }: WidgetProps) {
  const rev = useThemeRevision()
  const fontRev = useFontRev()
  const { sess, open } = useSessionsOpen()
  const quotes = useQuotes(TAPE.map((x) => x.symbol), { urgent: true })
  const qkey = TAPE.map((x) => { const q = quotes.get(x.symbol); return q ? `${q.price}|${q.changePct}` : '' }).join(',')
  const strip = useMemo(() => buildStrip(measureCtx(), quotes), [qkey, rev, fontRev])
  const ref = useRef<(() => void) | null>(null)
  const t0 = useRef(performance.now())
  useAnimationFrame(() => ref.current?.(), 30)
  const th = Math.min(h, 35)
  return <Painted box={rect(0, Math.floor((h - th) / 2), w, th)} handle={ref} deps={[strip, open, sess, rev]}
    paint={(g, cw, ch) => paintTape(g, cw, ch, strip, strip.w > 0 ? (((performance.now() - t0.current) / 1000) * TAPE_SPEED) % strip.w : 0, sess, open)} />
}

/** The Squawk wire: headlines, releases and movers by tab, EN/FR, with its scrolling strip. */
export function SquawkWidget({ w, h }: WidgetProps) {
  const active = usePageActive()
  const rev = useThemeRevision()
  const fontRev = useFontRev()
  const owner = useWidgetOwner('overview')
  const [fr, setFr] = useState<boolean>(() => !!get(SETTING_FR, lang() === 'fr'))
  const feed = useSquawkData(owner, active, fr)
  const sq = useRef(new SquawkGeo())
  const [sqTab, setSqTab] = useState<number>(() => Math.max(0, Math.min(3, Number(get(SETTING_TAB, 1)))))
  const [sqHover, setSqHover] = useState<SquawkHover>({ button: false, tab: -1, row: -1 })
  const [sqScroll, setSqScroll] = useState(0)
  const sqNow = useRef(0)
  sqNow.current = sqScroll
  const [ageTick, setAgeTick] = useState(0)
  useInterval(() => setAgeTick((x) => x + 1), 30000)
  const lastItems = useRef<SquawkItem[]>([])
  if (feed.items !== lastItems.current) {
    const a = lastItems.current, b = feed.items
    const same = a.length === b.length && a.every((x, i) => x.kind === b[i].kind && x.t === b[i].t && x.text === b[i].text && x.textFr === b[i].textFr && x.name === b[i].name && x.changePct === b[i].changePct && x.price === b[i].price)
    if (!same) sq.current.feedGen++
    lastItems.current = b
  }
  const s = sq.current
  s.feed = feed
  s.tab = sqTab
  s.scroll = sqScroll
  s.set(w, h, fr)
  const wireStrip = useMemo(() => buildWire(feed.items, fr), [s.feedGen, fr, rev, fontRev])
  const wireRef = useRef<(() => void) | null>(null)
  const t0 = useRef(performance.now())
  useAnimationFrame(() => wireRef.current?.(), 30)
  const wr = s.wireRect()
  return <>
    <Painted box={box(w, h)} deps={[s.feedGen, feed, fr, sqTab, sqHover, sqScroll, ageTick, rev]}
      paint={(g) => paintSquawk(g, s, sqHover, nowMs())}
      onMove={(x, y) => {
        const tr = s.tabRects()
        const hv = { button: inR(s.buttonRect(), x, y), tab: tr.findIndex((r) => inR(r, x, y)), row: s.rowAt(y) }
        if (hv.button !== sqHover.button || hv.tab !== sqHover.tab || hv.row !== sqHover.row) setSqHover(hv)
      }}
      onLeave={() => setSqHover({ button: false, tab: -1, row: -1 })}
      cursor={(x, y) => (inR(s.buttonRect(), x, y) || s.tabRects().some((r) => inR(r, x, y)) ? 'pointer' : 'default')}
      onDown={(x, y) => {
        if (inR(s.buttonRect(), x, y)) { const v = !fr; setFr(v); set(SETTING_FR, v); return }
        const i = s.tabRects().findIndex((r) => inR(r, x, y))
        if (i >= 0 && i !== sqTab) { setSqTab(i); setSqScroll(0); set(SETTING_TAB, i) }
      }}
      onWheel={(x, y, dy) => {
        if (!inR(s.listRect(), x, y)) return false
        const next = Math.max(0, Math.min(sqScroll + dy, s.maxScroll()))
        if (next === sqScroll) return false
        setSqScroll(next); return true
      }}
      // finger scrolling of the squawk list (kinetic, no overshoot; a tap still picks a tab)
      finger={{ get: () => sqNow.current, max: () => s.maxScroll(), set: (v) => { sqNow.current = v; setSqScroll(v) } }}
      tip={(x, y) => s.tipAt(x, y)} />
    <Painted box={wr} handle={wireRef} deps={[wireStrip, feed.status, rev]} style={{ pointerEvents: 'none' }}
      paint={(g, cw, ch) => paintWire(g, cw, ch, wireStrip, wireStrip ? (((performance.now() - t0.current) / 1000) * WIRE_SPEED) % wireStrip.w : 0, feed.status)} />
  </>
}

/** Risk Sentiment: the gauge and a year of history (risk.index, refreshed every 5 min and on the `risk` event). */
export function RiskWidget({ w, h }: WidgetProps) {
  const active = usePageActive()
  const rev = useThemeRevision()
  const [riskData, setRiskData] = useState<RiskData | null>(null)
  const [riskErr, setRiskErr] = useState('')
  const loadRisk = () => riskApi.index(240).then((d) => { setRiskData(d); setRiskErr('') }).catch((e) => setRiskErr(String(e?.message ?? e)))
  useEffect(() => { if (active) loadRisk() }, [active])
  useEffect(() => { if (!active) loadRisk() }, [])   // preload (hidden first mount): what showEvent loads
  useInterval(loadRisk, 5 * 60 * 1000)
  useEvent('risk', () => { riskApi.current().then((d) => { if (d) setRiskData(d) }).catch(() => {}) })
  const reading = useMemo(() => riskReading(riskData, riskErr), [riskData, riskErr])
  return <Painted box={box(w, h)} deps={[reading, rev]} paint={(g, cw, ch) => paintRisk(g, cw, ch, reading)}
    tip={(x, y) => inR(riskInfoRect(measureCtx()), x, y) ? reading.method || t('global', 'Risk appetite index 0–100 (risk-off < 40, neutral 40–60, risk-on > 60).\nWaiting for the risk index service.') : ''} />
}

/** Central Banks: the eight banks' rates, next meetings and odds. */
export function BanksWidget({ w, h }: WidgetProps) {
  const active = usePageActive()
  const rev = useThemeRevision()
  const owner = useWidgetOwner('overview')
  const [banks, setBanks] = useState<Banks>(initialBanks)
  const [tips, setTips] = useState<Map<string, string>>(new Map())
  const [bankRev, setBankRev] = useState(0)
  useEffect(() => { banksSetActive(owner, active).catch(() => {}) }, [owner, active])
  useEffect(() => () => { banksSetActive(owner, false).catch(() => {}) }, [owner])
  useEvent('centralbanks', () => setBankRev((x) => x + 1))
  const bankList = useRef<Bank[]>([])
  useEffect(() => {
    if (!active && bankList.current.length) return
    banksList().then((l) => { bankList.current = l; setBanks(banksRows(l, tips)) }).catch(() => {})
    checksList().then((c) => {
      const m = new Map<string, string>()
      for (const it of c.items) if (it.figure === 'Odds' && it.tip) m.set(it.ccy, it.tip)
      setTips(m)
    }).catch(() => {})
  }, [active, bankRev])
  useEffect(() => { if (bankList.current.length) setBanks(banksRows(bankList.current, tips)) }, [tips])
  return <Painted box={box(w, h)} deps={[banks, rev]} paint={(g, cw, ch) => paintBanks(g, cw, ch, banks, () => setBanks((b) => ({ ...b })))}
    tip={(x, y) => banksTip(banks, w, h, x, y)} />
}

/** The rotating globe with the sessions open now (15 fps). */
export function GlobeWidget({ w, h }: WidgetProps) {
  const rev = useThemeRevision()
  const { sess, open } = useSessionsOpen()
  const [dots, setDots] = useState<[number, number, number][]>([])
  useEffect(() => { landDots().then(setDots) }, [])
  const globe = useMemo(() => new DotGlobe(), [])
  const ref = useRef<(() => void) | null>(null)
  useAnimationFrame(() => ref.current?.(), 15)
  return <Painted box={box(w, h)} handle={ref} deps={[dots, sess, open, rev]} paint={(g, cw, ch) => paintGlobe(g, cw, ch, globe, dots, sess, open)} />
}

/** The Asset Registry: economies by region with their central bank; the ☆ adds one to the macro watchlist. */
export function RegistryWidget({ w, h }: WidgetProps) {
  const rev = useThemeRevision()
  const reg = useRef(new RegistryGeo())
  const [registry, setRegistry] = useState<Registry>({ tabs: [], status: t('global', 'CONNECTING…') })
  const [regTab, setRegTab] = useState<number>(() => Math.max(0, REGIONS.indexOf(String(get(SETTING_REGION, 'G20')))))
  const [watch, setWatch] = useState<Set<string>>(new Set())
  const [regHover, setRegHover] = useState({ tab: -1, row: -1 })
  const regMouse = useRef<{ x: number; y: number } | null>(null)
  const regRef = useRef<(() => void) | null>(null)
  const [regRev, setRegRev] = useState(0)
  const loadRegistry = () => Promise.all(GROUPS.map((g) => economies(g))).then((tabs) => {
    setRegistry({
      status: '',
      tabs: tabs.map((l) => l.map((e) => ({
        iso2: e.iso2, name: e.displayName.toUpperCase(), institution: e.badge, primary: e.hasPolicyRate, flag: e.flag,
        bankName: e.bankName ? e.bankName : e.hasPolicyRate ? t('global', 'Policy rate: BIS central bank policy-rate series') : t('global', 'No policy-rate series: World Bank data only'),
      }))),
    })
  }).catch(() => {})
  useEffect(() => { loadRegistry(); watchlistApi().then((wl) => setWatch(new Set(wl))).catch(() => {}) }, [])
  useEvent<string[]>('macro.watchlist', (wl) => { setWatch(new Set(wl)); loadRegistry() })
  reg.current.reg = registry
  reg.current.tab = regTab
  reg.current.W = w; reg.current.H = h
  useEffect(() => { reg.current.clampScroll(); setRegRev((x) => x + 1) }, [registry])
  // the title cursor's blink: only on its half-second phase
  const blink = useRef(cursorOn())
  useAnimationFrame(() => { const b = cursorOn(); if (b !== blink.current) { blink.current = b; regRef.current?.() } }, 10)
  const maxScroll = () => Math.max(0, reg.current.rows().length * 31.7 - (reg.current.H - 64))
  return <Painted box={box(w, h)} handle={regRef} deps={[registry, regTab, watch, regHover, regRev, rev]}
    paint={(g) => paintRegistry(g, reg.current, watch, regHover.tab, regHover.row, regMouse.current, cursorOn(), () => setRegRev((x) => x + 1))}
    onMove={(x, y) => {
      const r = reg.current
      regMouse.current = { x, y }
      const tb = r.tabRects().findIndex((q) => inR(q, x, y))
      const row = r.rowAt(y)
      if (tb !== regHover.tab || row !== regHover.row) setRegHover({ tab: tb, row })
      else if (row >= 0) regRef.current?.()
    }}
    onLeave={() => { regMouse.current = null; setRegHover({ tab: -1, row: -1 }) }}
    cursor={(x, y) => { const r = reg.current, row = r.rowAt(y); return r.tabRects().some((q) => inR(q, x, y)) || (row >= 0 && inR(r.starRect(row), x, y)) ? 'pointer' : 'default' }}
    onDown={(x, y) => {
      const r = reg.current, row = r.rowAt(y)
      if (row >= 0 && inR(r.starRect(row), x, y)) { toggleWatch(r.rows()[row].iso2).then((wl) => { setWatch(new Set(wl)); loadRegistry() }).catch(() => {}); return }
      const i = r.tabRects().findIndex((q) => inR(q, x, y))
      if (i >= 0 && i !== regTab) { setRegTab(i); r.scroll = 0; set(SETTING_REGION, REGIONS[i]) }
    }}
    onWheel={(_x, _y, dy) => {
      const r = reg.current
      const next = Math.max(0, Math.min(r.scroll + dy, maxScroll()))
      if (next === r.scroll) return false
      r.scroll = next; setRegRev((x) => x + 1); return true
    }}
    finger={{ get: () => reg.current.scroll, max: maxScroll, set: (v) => { reg.current.scroll = v; setRegRev((x) => x + 1) } }}
    tip={(x, y) => {
      const r = reg.current, k = r.rowAt(y)
      if (k >= 0 && inR(r.starRect(k), x, y)) return watch.has(r.rows()[k].iso2) ? t('global', 'Remove from the watchlist') : t('global', 'Add to the watchlist')
      return k >= 0 ? r.rows()[k].bankName : ''
    }} />
}

/** Currency Strength: the majors' strength lines (zoom by wheel or pinch, double-click resets), its timeframes. */
export function StrengthWidget({ w, h }: WidgetProps) {
  const active = usePageActive()
  const rev = useThemeRevision()
  const { sess, ready, sst } = useSessionsOpen()
  const sv = useRef(new StrengthView())
  const [svRev, setSvRev] = useState(0)
  const bump = () => setSvRev((x) => x + 1)
  const svOverlay = useRef<((r?: R) => void) | null>(null)
  const [tf, setTf] = useState<number>(() => { const i = TF_VALUES.indexOf(String(get(SETTING_TF, '1H'))); return i < 0 ? 2 : i })
  const fxGen = useRef(0)
  const zoomed = useRef(false)
  const loadFx = (refresh: boolean) => {
    const gen = ++fxGen.current, tfi = tf
    fxStrength.load(TIMEFRAMES[tfi], refresh).then((s) => {
      if (gen !== fxGen.current) return
      sv.current.setData(s); bump()
      const z = hook('DW_STRENGTH_ZOOM')
      if (z && !zoomed.current && s.times.length > 1) {
        zoomed.current = true
        const steps = Number(z), v = sv.current
        const anchor = v.hover ? v.barAt(v.mouse.x) : v.x1
        for (let i = 0; i < Math.abs(steps); i++) v.zoomAt(anchor, steps > 0 ? 0.87 : 1 / 0.87)
        bump()
      }
    }).catch((e) => { if (gen === fxGen.current) { sv.current.error = String(e?.message ?? e); bump() } })
  }
  useEffect(() => { sv.current.setTimeframe(tf); bump(); loadFx(false) }, [tf])
  useEvent<{ timeframe: string; loaded: number; total: number; done?: boolean }>('fxStrength', (p) => {
    if (p.timeframe !== TIMEFRAMES[tf]) return
    // newer data than the one shown (the last run's or the daemon's, shown at once) is ready
    if (p.done) { loadFx(false); return }
    if (sv.current.size() > 0) return
    sv.current.loaded = p.loaded; sv.current.total = p.total; bump()
  })
  // live refresh while visible; coming back after longer than one refresh period reloads at once
  const wasActive = useRef(active)
  useEffect(() => {
    if (active && !wasActive.current) {
      const at = sv.current.data?.loadedAt
      if (!at || Date.now() - Date.parse(at) >= TIMEFRAME_REFRESH_SEC[TIMEFRAMES[tf]] * 1000) loadFx(true)
    }
    wasActive.current = active
  }, [active])
  useInterval(() => loadFx(true), TIMEFRAME_REFRESH_SEC[TIMEFRAMES[tf]] * 1000)
  const pairSyms = useMemo(() => sv.current.data?.pairs.map((p) => p.symbol) ?? [], [sv.current.data?.pairs.length])
  const fxQuotes = useQuotes(pairSyms)
  const fxKey = pairSyms.map((s) => { const q = fxQuotes.get(s); return q ? `${q.time}|${q.price}` : '' }).join(',')
  useEffect(() => { const d = sv.current.data; if (d && applyQuotes(d, [...fxQuotes.values()])) { sv.current.ticked(); bump() } }, [fxKey])
  useEffect(() => {
    const hv = hook('DW_STRENGTH_HOVER')?.split(',').map(Number)
    if (hv && hv.length === 2 && hv.every(Number.isFinite)) { sv.current.mouse = { x: hv[0], y: hv[1] }; sv.current.hover = true }
  }, [])
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null)
  useAnimationFrame(() => svOverlay.current?.(sv.current.overlayRect()), 15)
  sv.current.W = w; sv.current.H = h; sv.current.zone = ready ? userZone() : ''
  return <>
    <Painted box={box(w, h)} deps={[svRev, tf, rev, sess.length, sst?.zone]} paint={(g) => sv.current.paintStatic(g)}
      onMove={(x, y) => {
        const v = sv.current
        v.mouse = { x, y }
        const was = v.hover
        v.hover = inR(v.hoverRect(), x, y)
        const hf = v.tfRects().findIndex((r) => inR(rect(r.x - 2, r.y - 4, r.w + 4, r.h + 8), x, y))
        if (hf !== v.hoverTf) { v.hoverTf = hf; bump() }
        if (v.hover || was) svOverlay.current?.()
      }}
      onLeave={() => { if (hook('DW_STRENGTH_HOVER')) return; const v = sv.current; if (v.hover || v.hoverTf >= 0) { v.hover = false; v.hoverTf = -1; bump() } }}
      cursor={(x, y) => (inR(sv.current.dropdownRect(), x, y) || sv.current.tfRects().some((r) => inR(rect(r.x - 2, r.y - 4, r.w + 4, r.h + 8), x, y)) ? 'pointer' : 'default')}
      onDown={(x, y, e) => {
        const v = sv.current
        const i = v.tfRects().findIndex((r) => inR(r, x, y))
        if (i >= 0) { if (i !== tf) { set(SETTING_TF, TF_VALUES[i]); setTf(i) } return }
        if (inR(v.dropdownRect(), x, y)) {
          const b = (e.currentTarget as HTMLElement).getBoundingClientRect(), d = v.dropdownRect()
          setMenu({ x: b.left + d.x, y: b.top + d.y + d.h + 2 })
        }
      }}
      onDouble={(x, y) => { if (inR(sv.current.plotRect(), x, y)) { sv.current.resetView(); bump() } }}
      onWheel={(x, y, _dy, steps) => {
        const v = sv.current
        if (!inR(v.plotRect(), x, y) || v.size() < 2) return false
        if (steps === 0) return true
        v.zoomAt(v.barAt(x), Math.pow(0.87, steps))
        v.mouse = { x, y }; v.hover = true
        bump(); return true
      }}
      touch={{ pinch: true }}   // two fingers zoom the strength chart (wheel steps)
      tip={(x, y) => sv.current.tipAt(x, y)} />
    <Painted box={box(w, h)} handle={svOverlay} deps={[svRev, rev]} style={{ pointerEvents: 'none' }} paint={(g) => sv.current.paintOverlay(g)} />
    {menu ? createPortal(
      <div style={{ position: 'fixed', inset: 0, zIndex: 5999 }} onMouseDown={() => setMenu(null)}>
        <div className="gl-menu" style={{ left: menu.x, top: menu.y }} onMouseDown={(e) => e.stopPropagation()}>
          <div className="on" onClick={() => setMenu(null)}>{t('global', 'FOREX · 8 majors, 28 pairs')}</div>
        </div>
      </div>, document.body) : null}
  </>
}
