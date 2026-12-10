// Data › Technical data, the order flow panel (the Qt app's FootprintPanel): what the pair records besides its bars, one
// tab each (only those it records): Footprint (a stored day's minutes and the levels of the minute picked), Book depth
// (a stored day's snapshots: the bands and the bids' share), Open interest (a stored day's 5-minute rows), Live book
// (the bands of the book kept in memory).
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { useEvent, useInterval } from '../../../core/page'
import { pal } from '../../../core/theme'
import { Panel, PillBar, Tip } from '../../../kit'
import { tdDepthDay, tdFootprintDay, tdFootprintLevels, tdLiveBook, tdOiDay, type DepthDayView, type FpDayView, type FpLevels, type LiveBook, type OiDayView, type SpecJson } from '../../../api/technicaldata'
import { hm, hms, int, mb, num, signedN, tr, ymd } from './common'

const venueName = (id: string) => (id === 'spot' ? tr('Spot') : tr('Perpetual USD-M'))
const BANDS = [-5, -4, -3, -2, -1, -0.2, 0.2, 1, 2, 3, 4, 5]
const fin = (v: number | null | undefined): v is number => v != null && Number.isFinite(v)

interface Col { head: string; tip?: string; left?: boolean }
function Table(props: { cols: Col[]; rows: number; cell: (r: number, c: number) => ReactNode; color?: (r: number, c: number) => string | undefined;
  bold?: (r: number, c: number) => boolean; sel?: number; onPick?: (r: number) => void; style?: React.CSSProperties; keepScroll?: boolean }) {
  const { cols, rows, cell, color, bold, sel, onPick } = props
  return (
    <div className="td-table micro" style={props.style}>
      <table>
        <thead><tr>{cols.map((c, i) => <th key={i} className={c.left ? 'l' : undefined}>{c.tip ? <Tip text={c.tip}><span>{c.head}</span></Tip> : c.head}</th>)}</tr></thead>
        <tbody>
          {Array.from({ length: rows }, (_, r) => (
            <tr key={r} className={(sel === r ? 'sel ' : '') + (onPick ? 'click' : '')} onClick={onPick ? () => onPick(r) : undefined}>
              {cols.map((c, i) => <td key={i} className={c.left ? 'l' : undefined} style={{ color: color?.(r, i), fontWeight: bold?.(r, i) ? 700 : undefined }}>{cell(r, i)}</td>)}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}

export function modesOf(market: string, spec: SpecJson | undefined): string[] {
  const binance = market.startsWith('BINANCE:')
  const m: string[] = []
  if (!binance || !spec) return m
  if (spec.footprint?.venues?.length) m.push('fp')
  if (spec.perp?.depth) m.push('depth')
  if (spec.perp?.oi) m.push('oi')
  if (spec.liveBook) m.push('live')
  return m
}

export function FootprintPanel({ market, spec, rev, phone, liveStarted, style, tab }: {
  market: string; spec: SpecJson; rev: number; phone: boolean; liveStarted: boolean; style?: React.CSSProperties
  /** a tab picked from outside (the steps hook): "fp" | "depth" | "oi" | "live", with "/<venue>" */
  tab?: { id: string; n: number } | null
}) {
  const p = pal()
  const modes = modesOf(market, spec)
  const fpVenues = spec.footprint?.venues ?? []
  const [modeIdx, setModeIdx] = useState(0)
  const mode = modes[Math.min(modeIdx, modes.length - 1)] ?? 'fp'
  const venues = mode === 'fp' ? fpVenues : mode === 'live' ? ['spot', 'perp'] : []
  const [venueIdx, setVenueIdx] = useState(0)
  const venue = venues[Math.min(venueIdx, venues.length - 1)] ?? ''
  // the day picked belongs to a market, mode and venue: another one's reads 0 (the newest, followed) at once, so a switch
  // asks once, for the right day, instead of first with the old market's day and again when a reset lands
  const dayKey = `${market}|${mode}|${venue}`
  const [daySel, setDaySel] = useState({ key: dayKey, day: 0 })
  const day = daySel.key === dayKey ? daySel.day : 0
  const setDay = (d: number) => setDaySel({ key: dayKey, day: d })
  const [fp, setFp] = useState<FpDayView | null>(null)
  const [depth, setDepth] = useState<DepthDayView | null>(null)
  const [oi, setOi] = useState<OiDayView | null>(null)
  const [pick, setPick] = useState(0)
  const [levels, setLevels] = useState<FpLevels | null>(null)
  const [live, setLive] = useState<LiveBook | null>(null)
  useEffect(() => { setDaySel({ key: dayKey, day: 0 }); setPick(0) }, [market, mode, venue])
  useEffect(() => {
    if (!tab) return
    const [m, v] = tab.id.split('/')
    const i = modes.indexOf(m)
    if (i < 0) return
    setModeIdx(i)
    const vs = m === 'fp' ? fpVenues : m === 'live' ? ['spot', 'perp'] : []
    if (v && vs.includes(v)) setVenueIdx(vs.indexOf(v))
  }, [tab?.n])
  // what the last load asked for: an answer for anything else (an earlier market, mode, venue or day) is dropped;
  // repeated live reads of the same book all apply
  const want = useRef('')
  const load = () => {
    if (!market || !modes.length) return
    const k = `${dayKey}|${day}`
    want.current = k
    const ok = () => want.current === k
    if (mode === 'fp' && venue) tdFootprintDay(market, venue, day).then((v) => { if (ok()) setFp(v) }).catch(() => {})
    else if (mode === 'depth') tdDepthDay(market, day).then((v) => { if (ok()) setDepth(v) }).catch(() => {})
    else if (mode === 'oi') tdOiDay(market, day).then((v) => { if (ok()) setOi(v) }).catch(() => {})
    else if (mode === 'live') tdLiveBook(market, venue).then((v) => { if (ok()) setLive(v) }).catch(() => {})
  }
  useEffect(load, [market, mode, venue, day, rev])
  useEvent('technicaldata', (e: { kind: string }) => { if (e.kind === 'live' && mode === 'live') load() })
  useInterval(() => { if (mode === 'live') load() }, mode === 'live' ? 1000 : null)
  const minutes = useMemo(() => (fp ? [...fp.minutes].reverse() : []), [fp]) // newest first
  useEffect(() => {
    const m = minutes[pick]
    if (!m || !fp) { setLevels(null); return }
    let alive = true // not 'live': the live book's state
    tdFootprintLevels(market, venue, fp.day, m.t).then((l) => { if (alive) setLevels(l) }).catch(() => { if (alive) setLevels(null) })
    return () => { alive = false }
  }, [minutes, pick])
  if (!modes.length) return null

  const days = mode === 'fp' ? fp?.days : mode === 'depth' ? depth?.days : mode === 'oi' ? oi?.days : undefined
  const shownDay = mode === 'fp' ? fp?.day : mode === 'depth' ? depth?.day : oi?.day
  const di = days && shownDay ? days.indexOf(shownDay) : -1
  const nav = mode !== 'live' ? (
    <>
      <Tip text={tr('The day before')}><button className="td-navbtn" disabled={di <= 0} onClick={() => days && setDay(days[di - 1])}>‹</button></Tip>
      <span className="td-day">{shownDay ? ymd(shownDay) : '—'}</span>
      <Tip text={tr('The day after')}><button className="td-navbtn" disabled={!days || di < 0 || di + 1 >= days.length} onClick={() => days && setDay(di + 2 === days.length ? 0 : days[di + 1])}>›</button></Tip>
    </>
  ) : null
  const modeNames = modes.map((m) => (m === 'fp' ? tr('Footprint') : m === 'depth' ? tr('Book depth') : m === 'oi' ? tr('Open interest') : tr('Live book')))
  const modeBar = <PillBar items={modeNames} current={modes.indexOf(mode)} onChange={(i) => setModeIdx(i)} px={phone ? 13 : 11} />
  const venueBar = venues.length ? <PillBar items={venues.map(venueName)} current={venues.indexOf(venue)} onChange={setVenueIdx} px={phone ? 13 : 11} /> : null
  const right = phone ? null : <>{modeBar}<span style={{ width: 4 }} />{venueBar}<span style={{ width: 2 }} />{nav}</>

  let info = ''
  let infoWarn = false
  let body: ReactNode = null
  if (mode === 'fp') {
    if (!fp || !fp.days.length) info = tr('No day stored yet for this market: the collection downloads the newest days first.')
    else {
      const buy = fp.minutes.reduce((a, m) => a + m.buy, 0), sell = fp.minutes.reduce((a, m) => a + m.sell, 0), trades = fp.minutes.reduce((a, m) => a + m.trades, 0)
      info = tr('%1 · %2 minutes · %3 trades · bought %4 · sold %5 · delta %6   —   %7 days stored (%8)', venueName(venue), fp.minutes.length, int(trades),
        num(buy, 2), num(sell, 2), signedN(buy - sell, 2), fp.days.length, mb(fp.bytes))
    }
    // shown: time, bought, sold, delta, POC, VA low, VA high, imb. buy, imb. sell, stacks, levels, trades, volume, open, high, low, close
    const cols: Col[] = [
      { head: tr('time (UTC)'), left: true }, { head: tr('bought'), tip: tr('Volume of the market orders that bought (lifted the ask)') },
      { head: tr('sold'), tip: tr('Volume of the market orders that sold (hit the bid)') }, { head: tr('delta'), tip: tr('Bought − sold') },
      { head: tr('POC'), tip: tr('Point of control: the level with the most volume') }, { head: tr('VA low'), tip: tr('Value area: 70 % of the minute\'s volume around the POC') },
      { head: tr('VA high'), tip: tr('Value area: 70 % of the minute\'s volume around the POC') },
      { head: tr('imb. buy'), tip: tr('Levels where buyers took at least 3 × what sellers gave one level below (diagonal)') },
      { head: tr('imb. sell'), tip: tr('Levels where sellers gave at least 3 × what buyers took one level above (diagonal)') },
      { head: tr('stacks'), tip: tr('Runs of 3 or more imbalances of one side: buy / sell') },
      { head: tr('levels'), tip: tr('Basis-point levels from the lowest traded price to the highest (one level = 0.01 % of the price)') },
      { head: tr('trades') }, { head: tr('volume') }, { head: tr('open') }, { head: tr('high') }, { head: tr('low') }, { head: tr('close') },
    ]
    const cell = (r: number, c: number): ReactNode => {
      const m = minutes[r], s = m.stats
      switch (c) {
        case 0: return hm(m.t)
        case 1: return num(m.buy, 3)
        case 2: return num(m.sell, 3)
        case 3: return signedN(m.buy - m.sell, 3)
        case 4: return num(s.poc, 2)
        case 5: return num(s.vaLow, 2)
        case 6: return num(s.vaHigh, 2)
        case 7: return s.buyImbalances
        case 8: return s.sellImbalances
        case 9: return `${s.buyStacks} / ${s.sellStacks}`
        case 10: return s.levels
        case 11: return int(m.trades)
        case 12: return num(m.buy + m.sell, 3)
        case 13: return num(m.open, 2)
        case 14: return num(m.high, 2)
        case 15: return num(m.low, 2)
        default: return num(m.close, 2)
      }
    }
    const color = (r: number, c: number) => {
      const m = minutes[r]
      if (c === 0) return p.textDim
      if (c === 16) return m.close >= m.open ? p.up : p.down
      if (c === 1) return p.up
      if (c === 2) return p.down
      if (c === 3) return m.buy - m.sell >= 0 ? p.up : p.down
      if (c === 7 && m.stats.buyImbalances) return p.up
      if (c === 8 && m.stats.sellImbalances) return p.down
      return p.text
    }
    const lv = levels?.rows ?? []
    const m = minutes[pick]
    body = (
      <div className={`td-fprow${phone ? ' phone' : ''}`}>
        <Table cols={cols} rows={minutes.length} cell={cell} color={color} sel={pick} onPick={setPick} />
        <div className="td-levels">
          <div className="td-levelshead">{m && levels?.rows ? tr('LEVELS AT %1 · %2 bp from %3 to %4', hm(m.t), m.levels, num(m.low, 2), num(m.high, 2)) : ''}</div>
          <Table style={{ flex: 1 }} cols={[{ head: tr('price') }, { head: tr('sold'), tip: tr('Volume of the market orders that sold (hit the bid)') },
            { head: tr('bought'), tip: tr('Volume of the market orders that bought (lifted the ask)') }, { head: tr('delta') }, { head: '', left: true }]}
            rows={lv.length}
            cell={(r, c) => {
              const x = lv[r]
              if (c === 0) return num(x.price, 2)
              if (c === 1) return x.bid > 0 ? num(x.bid, 3) : '·'
              if (c === 2) return x.ask > 0 ? num(x.ask, 3) : '·'
              if (c === 3) return x.bid + x.ask > 0 ? signedN(x.ask - x.bid, 3) : ''
              return [x.flags & 4 ? 'POC' : '', x.flags & 1 ? '▲' : '', x.flags & 2 ? '▼' : ''].filter(Boolean).join(' ')
            }}
            color={(r, c) => {
              const x = lv[r]
              if (c === 0) return x.inVa ? p.text : p.textMute
              if (c === 1) return x.flags & 2 ? p.down : p.text
              if (c === 2) return x.flags & 1 ? p.up : p.text
              if (c === 3) return x.ask - x.bid >= 0 ? p.up : p.down
              return p.textDim
            }}
            bold={(r, c) => (c === 1 && !!(lv[r].flags & 2)) || (c === 2 && !!(lv[r].flags & 1))} />
        </div>
      </div>
    )
  } else if (mode === 'depth' || mode === 'live') {
    const liveMode = mode === 'live'
    // live: the last 10 minutes on screen (24 h stay in memory); rows [ms, band 0 … 11, mid, cover bid %, cover ask %]
    const rows: (number | null)[][] = liveMode ? (live?.rows ?? []).slice(-600).reverse() : depth ? [...depth.samples].reverse() : []
    if (!liveMode) {
      info = !depth || !depth.days.length ? tr('No day stored yet: the collection downloads the newest days first.')
        : tr('Perpetual · %1 snapshots · cumulative depth (base asset) from the price out to each distance   —   %2 days stored (%3)', depth.samples.length, depth.days.length, mb(depth.bytes))
    } else if (live) {
      if (!live.available) {
        info = !live.started ? tr('The live book starts with the collection, 20 s after Deepwater opens (never in a test profile).')
          : tr('The live book of this market is not kept now (the pair is paused).')
      } else {
        const state = live.synced ? tr('synced') : live.feed === 'open' ? tr('syncing') : tr('connecting')
        info = tr('%1 · %2 · %3 levels in the book · bid %4 / ask %5 · %6 seconds of bands in memory (24 h kept), never on disk', venueName(venue), state,
          int(live.bookLevels ?? 0), fin(live.bestBid) && live.bestBid > 0 ? num(live.bestBid, 2) : '—', fin(live.bestAsk) && live.bestAsk > 0 ? num(live.bestAsk, 2) : '—',
          int(live.seconds ?? live.rows.length))
        infoWarn = !live.synced
      }
    }
    const band = (r: (number | null)[], k: number, side: number) => r[1 + (side ? 6 + k : 5 - k)]
    const share = (r: (number | null)[], k: number) => { const b = band(r, k, 0), a = band(r, k, 1); return fin(b) && fin(a) && a + b > 0 ? b / (a + b) : NaN }
    const shareK = [0, 1, 5]
    const cols: Col[] = [{ head: tr('time (UTC)'), left: true }]
    for (const s of ['±0.2 %', '±1 %', '±5 %']) cols.push({ head: tr('bids %1', s), tip: tr('Bids\' share of the depth on both sides out to that distance from the price (50 % = balanced)') })
    for (let k = 0; k < 6; k++) for (let side = 0; side < 2; side++) {
      const pct = BANDS[6 + k]
      cols.push({ head: `${side ? '+' : '−'}${num(pct, pct < 1 ? 1 : 0)} %`, tip: tr('Cumulative depth from the price out to that distance (base asset): bids below (−), asks above (+)') })
    }
    if (liveMode) { cols.push({ head: tr('mid'), tip: tr('Mid price') }); cols.push({ head: tr('snapshot reach'), tip: tr('How far from the price the order book snapshot reached (below / above): bands further out count only the levels updated since') }) }
    body = <Table cols={cols} rows={rows.length}
      cell={(r, c) => {
        const x = rows[r]
        if (c === 0) return hms(x[0] as number)
        if (c <= 3) { const v = share(x, shareK[c - 1]); return Number.isFinite(v) ? `${num(v * 100, 1)} %` : '—' }
        if (c < 16) { const v = band(x, Math.floor((c - 4) / 2), (c - 4) % 2); return fin(v) ? num(v, 1) : '—' }
        if (c === 16) return num(x[13], 2)
        return `−${num(x[14] ?? 0, 2)} / +${num(x[15] ?? 0, 2)} %`
      }}
      color={(r, c) => {
        if (c === 0) return p.textDim
        if (c <= 3) { const v = share(rows[r], shareK[c - 1]); return !Number.isFinite(v) ? p.textMute : v >= 0.5 ? p.up : p.down }
        if (c < 16) {
          // live: a band past the snapshot's reach may be short of the real depth
          const reach = liveMode ? Number(rows[r][(c - 4) % 2 ? 15 : 14] ?? 0) : 0
          if (reach > 0 && BANDS[6 + Math.floor((c - 4) / 2)] > reach + 1e-9) return p.textMute
          return (c - 4) % 2 ? p.down : p.up
        }
        return p.textDim
      }} />
  } else {
    const rows = oi ? [...oi.rows].reverse() : []
    info = !oi || !oi.days.length ? tr('No day stored yet: the collection downloads the newest days first.')
      : tr('Perpetual · open interest and long/short ratios every 5 minutes   —   %1 days stored', oi.days.length)
    const change = (r: number) => { const a = rows[r], b = rows[r + 1]; return b && fin(a.oi) && fin(b.oi) ? a.oi - b.oi : NaN }
    const ratio = (r: number, c: number) => { const x = rows[r]; return c === 4 ? x.topAccounts : c === 5 ? x.topPositions : c === 6 ? x.accounts : x.takerRatio }
    body = <Table cols={[{ head: tr('time (UTC)'), left: true }, { head: tr('open interest'), tip: tr('Contracts open on the perpetual, in the base asset') }, { head: tr('value (M$)') },
      { head: tr('change'), tip: tr('Open interest added (+) or closed (−) since the row before') },
      { head: tr('top accounts L/S'), tip: tr('Long / short ratio of the top 20 % traders by margin, counted by accounts') },
      { head: tr('top positions L/S'), tip: tr('Long / short ratio of the top 20 % traders by margin, counted by position size') },
      { head: tr('accounts L/S'), tip: tr('Long / short ratio of all accounts') }, { head: tr('takers buy/sell'), tip: tr('Volume bought by market orders / volume sold by market orders') }]}
      rows={rows.length}
      cell={(r, c) => {
        const x = rows[r]
        if (c === 0) return hm(x.t)
        if (c === 1) return num(x.oi, 1)
        if (c === 2) return fin(x.oiValue) ? num(x.oiValue / 1e6, 1) : '—'
        if (c === 3) { const v = change(r); return Number.isFinite(v) ? signedN(v, 1) : '—' }
        return num(ratio(r, c), 3)
      }}
      color={(r, c) => {
        if (c === 0) return p.textDim
        if (c === 3) { const v = change(r); return !Number.isFinite(v) ? p.textMute : v >= 0 ? p.up : p.down }
        if (c >= 4) { const v = ratio(r, c); return !fin(v) ? p.textMute : v >= 1 ? p.up : p.down }
        return p.text
      }} />
  }
  return (
    <Panel title={tr('Order flow')} className="td-fp" style={style} right={right}
      info={tr('What the pair records besides its bars, as technical-data.sqlite keeps it, one tab each. Footprint: buyers and sellers at every price level, minute by minute, from Binance\'s daily trade archives, on levels of one basis point (0.01 % of the price); pick a minute to see its levels (imbalances: ratio 3, as the Charts footprint). Book depth: the perpetual\'s order book out to ±0.2 … ±5 % of the price, every ~30 s. Open interest: the perpetual\'s open contracts and long/short ratios, every 5 minutes. Live book: the same bands from the order book kept in memory, every second, never on disk.')}>
      {phone ? <><div className="td-modescroll">{modeBar}</div><div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>{venueBar}<span style={{ flex: 1 }} />{nav}</div></> : null}
      <div className="td-info" style={infoWarn ? { color: p.warn } : undefined}>{info}</div>
      {body}
    </Panel>
  )
}
