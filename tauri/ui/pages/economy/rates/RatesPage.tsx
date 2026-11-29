// Economy › Rates (the Qt app's economy::RatesPage): the 8 central banks' next-meeting odds (table), the implied curve,
// implied points, next-meeting distribution and odds evolution of the selected bank, Polymarket's status, and the
// committees with their last decisions and votes. Hooks: DW_RATES_BANK (FED…), DW_RATES_SCROLL (px).
import { useEffect, useMemo, useRef, useState } from 'react'
import '../economy.css'
import './rates.css'
import { t, locale } from '../../../core/i18n'
import { hook, useEvent, useInterval, usePageActive, useRpc } from '../../../core/page'
import { openWebLink } from '../../../core/ipc'
import { useCanvas } from '../../../core/canvas'
import { font, map } from '../../../core/theme'
import { Tip, TipBox } from '../../../kit'
import { banksSetActive, type Bank, type Odds } from '../../../api/centralbanks'
import type { Checks, CheckItem } from '../../../api/rates'
import { eco, probText, signedBp } from '../eco'

const C = (h: string) => map(h)
const fin = (v: number | null | undefined): v is number => v != null && Number.isFinite(v)
const fmtMd = (d: string, fmt: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(locale(), { ...fmt, timeZone: 'UTC' }).format(new Date(d + 'T12:00:00Z'))
/** "Dec 09 '26" */
const shortDate = (d: string) => `${fmtMd(d, { month: 'short' })} ${d.slice(8, 10)} '${d.slice(2, 4)}`
const BUCKETS = ['-50+bps', '-25bps', '', '+25bps', '+50+bps']
const bucketName = (k: number) => (k === 2 ? t('economy', 'No change') : BUCKETS[k])
const at = (o: Odds, k: number) => [o.cut50, o.cut25, o.hold, o.hike25, o.hike50][k] ?? 0
const trData = (s: string) => t('economy', s)

export default function RatesPage() {
  const active = usePageActive()
  const owner = useRef(`rates#${Math.random().toString(36).slice(2)}`).current
  useEffect(() => { banksSetActive(owner, active).catch(() => {}) }, [active])
  useEffect(() => () => { banksSetActive(owner, false).catch(() => {}) }, [])
  const [rev, setRev] = useState(0)
  useEvent('centralbanks', () => setRev((r) => r + 1))
  const banks = useRpc<Bank[]>('centralbanks.list', null, [rev], 60_000)
  const checks = useRpc<Checks>('checks.list', null, [Math.floor(rev / 4)], 120_000)
  const poly = useRpc<{ reachable: boolean; status: string }>('centralbanks.polymarket', null, [rev])
  const [selected, setSelected] = useState(() => (hook('DW_RATES_BANK') ?? 'FED').toUpperCase())
  const [chip, setChip] = useState(0)
  const [keyData, setKeyData] = useState(false)
  const [collapsed, setCollapsed] = useState(false)
  const [phase, setPhase] = useState(0)
  useInterval(() => setPhase((p) => p + 1), 500)
  const scroller = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const sc = Number(hook('DW_RATES_SCROLL') ?? 0)
    if (sc > 0) setTimeout(() => { if (scroller.current) scroller.current.scrollTop = sc }, Number(hook('DW_RATES_HOOK_DELAY') ?? 5000))
  }, [])
  const [width, setWidth] = useState(1578)
  useEffect(() => {
    const el = scroller.current
    if (!el) return
    const ro = new ResizeObserver(() => setWidth(el.clientWidth))
    ro.observe(el)
    return () => ro.disconnect()
  }, [])
  const list = banks.data ?? []
  const bank = list.find((b) => b.id === selected)
  const item = (ccy: string, fig: string): CheckItem | undefined => checks.data?.items.find((i) => i.ccy === ccy && i.figure === fig)
  const differs = (b: Bank, fig: string) => (item(b.currency, fig)?.verdict === 'Differ' ? '≠ ' : '')
  const checkedOdds = (b: Bank) => {
    const it = item(b.currency, 'Odds')
    if (!it || !it.others.length) return ''
    return '\n' + (it.line ? it.line + '\n' : '') + t('checks', 'Other sources: %1', it.othersText)
  }
  const W = Math.min(width - 20, 2400), L = Math.floor((width - W) / 2), S = W / 1558
  const twoCol = W >= 1380
  const panelH = twoCol ? Math.max(384, Math.min(560, ((W - 11) / 2) * 0.497)) : 384
  let hike = 0, hold = 0, cut = 0, priced = 0, week = 0
  for (const b of list) {
    if (b.daysToNext >= 0 && b.daysToNext <= 7) week++
    if (!b.action) continue
    priced++
    if (b.action === 'Hike') hike++; else if (b.action === 'Cut') cut++; else hold++
  }
  const countTip = t('economy', 'Counted over the %1 of %2 banks with market pricing; hover a row in the table for its source.', priced, list.length || 8)
  const note = t('economy', 'Odds computed by Deepwater: Fed CME 30-day fed funds · ECB CME 3M €STR · BoE BoE OIS forward curve · BoJ JPX 3M TONA · SNB Eurex 3M SARON · BoC MX 3M CORRA · RBA/RBNZ FinancialJuice picture (OCR, validated). Hover a row for its source. Polymarket: see below.')
  const pricingMsg = !bank ? '—' : bank.priced ? '' : bank.pricingNote || t('economy', 'Loading futures…')
  const icons = [t('economy', 'Sources: NY Fed, ECB, BoE, BoC, SNB, BIS, CME via Yahoo, Montréal Exchange, JPX, Eurex, Fed/BoE statements'),
    t('economy', 'Pinning panels is not available on this page'), t('economy', 'Layout lock is not available on this page'), t('economy', 'Collapse / expand the panel'),
    t('economy', 'Floating panels are not available on this page'), t('economy', 'Closing the panel is not available on this page')]

  // table columns (the reference positions scaled to the width)
  const xPill = 349 * S, xRate = Math.max(559 * S, xPill + 60 + 90), xMeet = xRate + Math.max(11 * S, 14)
  const xImpl = Math.max(939 * S, xMeet + 120 + 60)
  const stretched = xImpl > 939 * S
  const step = stretched ? Math.max(0, (Math.min(1328 * S, W - 11 - 100 - 18) - xImpl) / 3) : 129.7 * S
  const xCut = xImpl + (stretched ? step : 130 * S), xHold = stretched ? xCut + step : 1198 * S, xHike = stretched ? xHold + step : 1328 * S

  return (
    <div className="eco-page rates-page">
      <div className="rates-frame">
        <div className="rates-frame-head">
          <span className="grip">{Array.from({ length: 6 }, (_, i) => <i key={i} />)}</span>
          <span className="title">{t('economy', 'INTEREST RATE PROBABILITY')}</span>
          <span className="icons">
            {['☼', '⊤', '⊓', collapsed ? '⌃' : '⌄', '⤢', '✕'].map((g, i) => (
              <Tip key={i} text={icons[i]}><button className={i === 3 ? 'act' : ''} onClick={() => i === 3 && setCollapsed(!collapsed)}>{g}</button></Tip>
            ))}
          </span>
        </div>
        <div className="rates-scroll" ref={scroller} hidden={collapsed}>
          <div className="rates-body" style={{ width: W, marginLeft: L }}>
            <div className="rates-top">
              <i className="live" style={{ background: phase % 3 !== 2 ? C('#f3ce0b') : C('#6e6d22') }} />
              <span className="h">{t('economy', 'Interest Rate Probability')}</span>
            </div>
            <div className="eco-micro rates-sub">{t('economy', 'NEXT-MEETING OVERVIEW · 8 CENTRAL BANKS')}</div>
            <div className="rates-cards">
              {[[hike, priced, eco.cyan(), t('economy', 'PRICED TO HIKE')], [hold, priced, C('#afb0b1'), t('economy', 'PRICED TO HOLD')],
                [cut, priced, eco.red(), t('economy', 'PRICED TO CUT')], [week, list.length || 8, C('#afb0b1'), t('economy', 'MEETING THIS WEEK')]].map(([n, of, c, lab], i) => (
                <Tip key={i} text={i < 3 ? countTip : ''}>
                  <div className="rates-card"><div><b style={{ color: c as string }}>{n as number}</b><span>/ {of as number}</span></div><div className="lab">{lab as string}</div></div>
                </Tip>
              ))}
            </div>
            <Tip text={note}><div className="rates-note"><i />{note}</div></Tip>
            <div className="rates-table">
              <div className="rates-row head">
                <span style={{ left: 11 }}>{t('economy', 'BANK')}</span>
                <span className="r" style={{ right: W - xRate }}>{t('economy', 'RATE')}</span>
                <span style={{ left: xMeet }}>{t('economy', 'NEXT MEETING')}</span>
                <span className="r" style={{ right: W - xImpl }}>{t('economy', 'IMPL BP')}</span>
                <span className="r" style={{ right: W - xCut, color: C('#c0504a') }}>{t('economy', 'CUT')}</span>
                <span className="r" style={{ right: W - xHold, color: C('#6a6861') }}>{t('economy', 'HOLD')}</span>
                <span className="r" style={{ right: W - xHike, color: eco.cyan() }}>{t('economy', 'HIKE')}</span>
                <span className="r" style={{ right: 11 }}>{t('economy', 'BIAS')}</span>
              </div>
              {list.map((b) => {
                const o = b.nextOdds
                const nm = b.nextMeeting
                const sub = b.rateSince ? t('economy', 'since %1', fmtMd(b.rateSince, { month: 'short', day: 'numeric' })) : b.rateAsOf ? t('economy', 'as of %1', fmtMd(b.rateAsOf, { month: 'short', day: 'numeric' })) : b.rateNote
                const wk = fin(b.impliedBp) && fin(b.impliedBpWeekAgo) ? b.impliedBp - b.impliedBpWeekAgo : null
                const rateTip = item(b.currency, 'Policy rate')?.tip ?? ''
                const pricingTip = b.priced ? b.pricingSource + (b.pricingNote ? '. ' + b.pricingNote : '') + checkedOdds(b) : b.pricingNote
                return (
                  <div key={b.id} className={`rates-row ${b.id === selected ? 'sel' : ''}`} onClick={() => { setSelected(b.id); setChip(0) }}>
                    <img src={`/flags/${b.iso2 === 'ez' ? 'eu' : b.iso2}.svg`} style={{ left: 11 }} width={20} height={14} alt="" />
                    <span className="code" style={{ left: 38 }}>{b.shownCode}</span>
                    <span className="name" style={{ left: 38 }}>{['SNB', 'RBA', 'RBNZ', 'ECB'].includes(b.id) ? b.shownCode : b.shownName}</span>
                    {b.action && <span className={`pill ${b.action.toLowerCase()}`} style={{ left: xPill }}><i />{t('economy', b.action)}</span>}
                    <Tip text={rateTip}><span className="rate" style={{ right: W - xRate }}>{fin(b.rate) ? differs(b, 'Policy rate') + b.rate.toFixed(2) + '%' : '—'}</span></Tip>
                    <span className="sub" style={{ right: W - xRate }}>{sub}</span>
                    <Tip text={!nm?.verified && nm ? t('economy', "Date entered by hand from a secondary source: the bank's site refuses programs. Verify on %1", b.scheduleUrl) : item(b.currency, 'Meeting')?.verdict === 'Differ' ? item(b.currency, 'Meeting')!.tip : ''}>
                      <span className="meet" style={{ left: xMeet }}>{nm ? differs(b, 'Meeting') + shortDate(nm.decision) + (nm.verified ? '' : '*') : '—'}</span>
                    </Tip>
                    {nm && <span className="days" style={{ left: xMeet + 1 }}>{b.daysToNext <= 0 ? t('economy', 'today') : t('economy', 'in %1d', b.daysToNext)}</span>}
                    {!b.priced || !o.valid ? (
                      <Tip text={pricingTip}>
                        <span className="nofeed-zone" style={{ left: xImpl - 100, right: 0 }}>
                          {[xImpl, xCut, xHold, xHike].map((x, k) => <span key={k} className="dash" style={{ right: W - x }}>—</span>)}
                          <span className="bias none" style={{ right: 11 }}>{t('economy', 'NO FEED')}</span>
                        </span>
                      </Tip>
                    ) : (
                      <>
                        <Tip text={pricingTip}><span className="impl" style={{ right: W - xImpl, color: (b.impliedBp ?? 0) >= 0 ? eco.cyan() : eco.red() }}>{differs(b, 'Odds') + signedBp(b.impliedBp)}</span></Tip>
                        <span className="wk" style={{ right: W - xImpl, color: !fin(wk) ? C('#4b4633') : wk >= 0 ? C('#3fc7b4') : eco.red() }}>{t('economy', '%1 1w', fin(wk) ? signedBp(wk) : '—')}</span>
                        <span className="odd" style={{ right: W - xCut, color: eco.red() }}>{((o.cut ?? 0) * 100).toFixed(1)}%</span>
                        <span className="odd" style={{ right: W - xHold, color: C('#c9c7c0') }}>{((o.hold ?? 0) * 100).toFixed(1)}%</span>
                        <span className="odd b" style={{ right: W - xHike, color: eco.cyan() }}>{((o.hike ?? 0) * 100).toFixed(1)}%</span>
                        <span className={`bias ${b.bias.toLowerCase()}`} style={{ right: 11 }}>{trData(b.bias)} {b.biasPct}</span>
                      </>
                    )}
                  </div>
                )
              })}
            </div>
            <Heading text={t('economy', 'TERMINAL DATA')} />
            <div className={`rates-panels ${twoCol ? 'two' : ''}`}>
              <Panel h={panelH} title={t('economy', 'IMPLIED INTEREST RATE CURVE')} info={t('economy', "Policy rate implied after each upcoming meeting: today's rate plus the cumulative implied change, computed by Deepwater from futures.")}>
                {pricingMsg ? <NoData msg={pricingMsg} /> : <CurveChart b={bank!} />}
              </Panel>
              <Panel h={panelH} title={t('economy', 'IMPLIED POINTS')} info={t('economy', 'Implied change at each meeting, in basis points (computed by Deepwater from futures).')}>
                {pricingMsg ? <NoData msg={pricingMsg} /> : <PointsChart b={bank!} />}
              </Panel>
              <Panel h={panelH} title={t('economy', 'NEXT MEETING PROBABILITY')} info={t('economy', "Probability of each outcome at the next meeting versus today's rate (computed by Deepwater from futures, 25 bp steps).")}>
                {pricingMsg ? <NoData msg={pricingMsg} /> : <NextChart b={bank!} />}
              </Panel>
              <Panel h={panelH} title={t('economy', 'ODDS EVOLUTION (TERMINAL)')} info={t('economy', 'Outcome odds for the chosen meeting over the last month, recomputed from each futures close (hourly for the Fed).')}>
                {pricingMsg ? <NoData msg={pricingMsg} /> : <OddsEvolution b={bank!} all={list} chip={chip} setChip={setChip} keyData={keyData} setKeyData={setKeyData} />}
              </Panel>
            </div>
            <Heading text={t('economy', 'POLYMARKET')} />
            <div className={`rates-panels ${twoCol ? 'two' : ''}`}>
              {[t('economy', 'NEXT MEETING PROBABILITY'), t('economy', 'ODDS EVOLUTION (POLYMARKET)')].map((title) => (
                <Panel key={title} h={panelH} title={title} info={t('economy', "Polymarket's own odds, the reference's second source. Shown only when its API is reachable.")}>
                  <div className="rates-poly">
                    <svg width="34" height="34" viewBox="-17 -17 34 34"><circle r="16" /><line x1="-7" y1="-7" x2="7" y2="7" /></svg>
                    <b>{poly.data?.reachable ? t('economy', 'POLYMARKET MARKETS NOT WIRED') : t('economy', 'POLYMARKET UNREACHABLE')}</b>
                    <p>{poly.data?.status ?? t('economy', 'Not checked yet')}</p>
                  </div>
                </Panel>
              ))}
            </div>
            <Heading text={t('economy', 'COMMITTEES & VOTES')} />
            <div className="rates-comm-head">
              <span className="eco-micro">{t('economy', 'POLICY COMMITTEES — CHAIRS, DECISIONS & VOTES')}</span>
              <span className="src">{t('economy', "From each bank's own official statement where it publishes one · otherwise read from its rate series")}</span>
            </div>
            <Committees banks={list} selected={selected} S={S} W={W} />
          </div>
        </div>
      </div>
    </div>
  )
}

function Heading({ text }: { text: string }) {
  return <div className="eco-heading rates-heading"><i /><span>{text}</span><b /></div>
}
function Panel({ h, title, info, children }: { h: number; title: string; info: string; children: React.ReactNode }) {
  return (
    <div className="rates-panel" style={{ height: h }}>
      <div className="rates-panel-head"><span>{title}</span><Tip text={info}><span className="info">i</span></Tip></div>
      <div className="rates-panel-body">{children}</div>
    </div>
  )
}
function NoData({ msg }: { msg: string }) {
  return <div className="rates-nodata">{msg}</div>
}

function yGrid(g: CanvasRenderingContext2D, pl: { x: number; y: number; w: number; h: number }, lo: number, hi: number, step: number, lab: (v: number) => string, labelRight: number) {
  g.font = font.mono(10)
  for (let v = lo; v <= hi + step * 1e-6; v += step) {
    const y = Math.round(pl.y + pl.h - ((v - lo) / (hi - lo)) * pl.h)
    g.fillStyle = C('#1f2012'); g.fillRect(pl.x, y, pl.w, 1)
    g.fillStyle = C('#6a6961'); g.textAlign = 'right'; g.fillText(lab(v), labelRight, y + 4)
  }
  g.textAlign = 'left'
}

function CurveChart({ b }: { b: Bank }) {
  const ref = useCanvas((g, w, h) => {
    const pl = { x: 98, y: 32, w: w - 98 - 25, h: h - 67 }
    const v = [b.rate ?? 0, ...b.path.map((p) => p.rate ?? NaN)].filter(Number.isFinite)
    const labs = [t('economy', 'Now'), ...b.path.map((p) => shortDate(p.meeting.decision))]
    const lo = Math.min(...v), hi = Math.max(...v)
    const ylo = Math.floor((lo - 0.2) / 0.25) * 0.25, yhi = Math.ceil((hi + 0.12) / 0.25) * 0.25
    const Y = (x: number) => pl.y + pl.h - ((x - ylo) / (yhi - ylo)) * pl.h
    yGrid(g, pl, ylo, yhi, 0.25, (x) => x.toFixed(3) + '%', 59)
    const n = v.length, pitch = (pl.w - 30) / Math.max(1, n - 1)
    const pts = v.map((x, i) => [pl.x + 21 + i * pitch, Y(x)] as [number, number])
    const line = new Path2D()
    line.moveTo(pts[0][0], pts[0][1])
    for (let i = 1; i < n; i++) { const a = pts[i - 1], c = pts[i], dx = (c[0] - a[0]) / 3; line.bezierCurveTo(a[0] + dx, a[1], c[0] - dx, c[1], c[0], c[1]) }
    const fill = new Path2D(line)
    fill.lineTo(pts[n - 1][0], pl.y + pl.h + 16); fill.lineTo(pts[0][0], pl.y + pl.h + 16); fill.closePath()
    const gr = g.createLinearGradient(0, pl.y, 0, pl.y + pl.h); gr.addColorStop(0, C('#0d3131')); gr.addColorStop(1, C('#080d0b'))
    g.fillStyle = gr; g.fill(fill)
    g.setLineDash([4, 3]); g.strokeStyle = C('#4a5042'); g.lineWidth = 1
    g.beginPath(); g.moveTo(pl.x, Y(b.rate ?? 0)); g.lineTo(pl.x + pl.w, Y(b.rate ?? 0)); g.stroke(); g.setLineDash([])
    g.strokeStyle = C('#2cb1bf'); g.lineWidth = 1.6; g.stroke(line)
    g.textAlign = 'center'
    pts.forEach(([x, y], i) => {
      g.beginPath(); g.arc(x, y, 2.8, 0, Math.PI * 2); g.fillStyle = C('#6fd5dc'); g.fill(); g.strokeStyle = C('#16595e'); g.lineWidth = 1.2; g.stroke()
      g.font = font.mono(10); g.fillStyle = C('#8f8d87'); g.fillText(v[i].toFixed(2) + '%', x, y - 11)
      if (i % 2 === 0) { g.fillStyle = C('#6a6961'); g.fillText(labs[i], x, h - 12) }
    })
    g.textAlign = 'left'; g.font = font.sans(11); g.fillStyle = C('#686962'); g.fillText(t('economy', 'Current'), pts[0][0] - 25, Y(b.rate ?? 0) + 14)
  }, [b])
  return <div className="rates-canvas-box"><canvas ref={ref} className="rates-canvas" /></div>
}

function PointsChart({ b }: { b: Bank }) {
  const ref = useCanvas((g, w, h) => {
    const pl = { x: 60, y: 32, w: w - 80, h: h - 67 }
    let lo = 0, hi = 0
    for (const p of b.path) { lo = Math.min(lo, p.bp ?? 0); hi = Math.max(hi, p.bp ?? 0) }
    const step = hi - lo > 60 ? 20 : hi - lo > 24 ? 10 : 5
    const ylo = Math.floor((lo - 2) / step) * step, yhi = Math.ceil((hi + 2) / step) * step
    const Y = (x: number) => pl.y + pl.h - ((x - ylo) / (yhi - ylo)) * pl.h
    yGrid(g, pl, ylo, yhi, step, (x) => x.toFixed(0) + ' bps', 51)
    g.fillStyle = C('#31291e'); g.fillRect(pl.x, Math.round(Y(0)), pl.w, 1)
    const n = b.path.length, pitch = pl.w / Math.max(1, n)
    g.textAlign = 'center'
    b.path.forEach((p, i) => {
      const v = p.bp ?? 0, cx = pl.x + (i + 0.5) * pitch, y0 = Y(0), y1 = Y(v)
      g.fillStyle = v >= 0 ? C('#19daf1') : C('#f46a5d'); g.fillRect(cx - 14.5, Math.min(y0, y1), 29, Math.max(1, Math.abs(y1 - y0)))
      g.font = font.mono(10); g.fillStyle = C('#97948c'); g.fillText(signedBp(v), cx, Math.min(y0, y1) - 6)
      if (i % 2 === 0) { g.fillStyle = C('#6a6961'); g.fillText(shortDate(p.meeting.decision), cx, h - 12) }
    })
    g.textAlign = 'left'
  }, [b])
  return <div className="rates-canvas-box"><canvas ref={ref} className="rates-canvas" /></div>
}

function NextChart({ b }: { b: Bank }) {
  const [hov, setHov] = useState<{ k: number; x: number; y: number } | null>(null)
  const geo = useRef({ x: 0, w: 1 })
  const ref = useCanvas((g, w, h) => {
    const pl = { x: 56, y: 32, w: w - 78, h: h - 71 }
    geo.current = { x: pl.x, w: pl.w }
    yGrid(g, pl, 0, 100, 20, (x) => x.toFixed(0) + '%', 48)
    const o = b.nextOdds, pitch = pl.w / 5, bottom = pl.y + pl.h
    g.textAlign = 'center'
    for (let k = 0; k < 5; k++) {
      const v = at(o, k), cx = pl.x + (k + 0.5) * pitch, y = bottom - v * pl.h
      g.fillStyle = eco.outcome(k)
      if (v < 0.01) g.fillRect(cx - 23.5, bottom - 2, 47, 2); else g.fillRect(cx - 23.5, y, 47, bottom - y)
      g.font = font.mono(11); g.fillStyle = C('#b0aea8'); g.fillText(probText(v), cx, Math.min(y, bottom - 2) - 8)
      g.fillStyle = C('#7a7770'); g.fillText(bucketName(k), cx, bottom + 20)
    }
    g.fillStyle = C('#3a1e14'); g.fillRect(pl.x, bottom, pl.w, 1)
    if (hov) {
      const x = pl.x + (hov.k + 0.5) * pitch
      g.setLineDash([4, 3]); g.strokeStyle = 'rgba(255,255,255,0.78)'; g.beginPath(); g.moveTo(x, pl.y); g.lineTo(x, bottom); g.stroke(); g.setLineDash([])
    }
    g.font = font.mono(8); g.fillStyle = C('#3e3b34'); g.textAlign = 'right'
    g.fillText(`${b.nextMeeting ? shortDate(b.nextMeeting.decision) : ''} · ${b.pricingSource.toUpperCase()}`.slice(0, Math.floor(w / 5)), w - 10, h - 4)
    g.textAlign = 'left'
  }, [b, hov?.k])
  return (
    <>
      <div className="rates-canvas-box"><canvas ref={ref} className="rates-canvas"
        onMouseMove={(e) => { const r = e.currentTarget.getBoundingClientRect(); const x = e.clientX - r.left; const k = Math.floor(((x - geo.current.x) / geo.current.w) * 5); setHov(k >= 0 && k < 5 ? { k, x: e.clientX, y: e.clientY } : null) }}
        onMouseLeave={() => setHov(null)} /></div>
      {hov && <TipBox x={hov.x} y={hov.y}>{`${bucketName(hov.k)}  ${probText(at(b.nextOdds, hov.k))}`}</TipBox>}
    </>
  )
}

function OddsEvolution({ b, all, chip, setChip, keyData, setKeyData }: { b: Bank; all: Bank[]; chip: number; setChip: (i: number) => void; keyData: boolean; setKeyData: (v: boolean) => void }) {
  const [mouse, setMouse] = useState<{ x: number; y: number; cx: number; cy: number } | null>(null)
  const h = useMemo(() => b.history.filter((s) => chip < s.meetings.length).map((s) => [Date.parse(s.t) / 1000, s.meetings[chip]] as [number, Odds]), [b, chip])
  const geo = useRef({ pl: { x: 0, y: 0, w: 1, h: 1 }, t0: 0, t1: 1 })
  const ref = useCanvas((g, w, hh) => {
    // legend
    let lx = w - 14
    g.font = font.mono(10)
    for (let k = 4; k >= 0; k--) {
      const tw = g.measureText(bucketName(k)).width
      lx -= tw
      g.fillStyle = C('#928d85'); g.fillText(bucketName(k), lx, 10)
      g.beginPath(); g.arc(lx - 10, 6, 3.2, 0, Math.PI * 2); g.fillStyle = '#ffffff'; g.fill(); g.strokeStyle = eco.outcome(k); g.lineWidth = 2; g.stroke()
      lx -= 32
    }
    const pl = { x: 56, y: 26, w: w - 76, h: hh - 26 - 34 }
    yGrid(g, pl, 0, 100, 20, (x) => x.toFixed(0) + '%', 48)
    g.setLineDash([4, 3]); g.strokeStyle = C('#5a2a20'); g.lineWidth = 1; g.beginPath(); g.moveTo(pl.x, pl.y + pl.h / 2); g.lineTo(pl.x + pl.w, pl.y + pl.h / 2); g.stroke(); g.setLineDash([])
    if (h.length < 2) {
      g.font = font.mono(10); g.fillStyle = C('#6a6961'); g.textAlign = 'center'
      g.fillText(b.historySource.includes('recorded') ? t('economy', "History builds up from this app's own hourly snapshots (none older yet).") : t('economy', 'Not enough history yet.'), pl.x + pl.w / 2, pl.y + pl.h / 2)
      g.textAlign = 'left'
      return
    }
    const t0 = h[0][0], t1 = Math.max(t0 + 1, h[h.length - 1][0])
    geo.current = { pl, t0, t1 }
    const X = (t: number) => pl.x + ((t - t0) / (t1 - t0)) * pl.w
    const Yp = (v: number) => pl.y + pl.h - v * pl.h
    for (const k of [2, 3]) {
      g.beginPath(); g.moveTo(X(t0), pl.y + pl.h)
      let prev = NaN
      for (const [tt, o] of h) { const x = X(tt); if (Number.isFinite(prev)) g.lineTo(x, prev); g.lineTo(x, Yp(at(o, k))); prev = Yp(at(o, k)) }
      g.lineTo(X(t1), pl.y + pl.h); g.closePath()
      g.fillStyle = k === 2 ? 'rgba(196,198,199,0.086)' : 'rgba(0,194,189,0.078)'; g.fill()
    }
    for (let k = 0; k < 5; k++) {
      g.beginPath()
      h.forEach(([tt, o], i) => { const x = X(tt), y = Yp(at(o, k)); if (!i) g.moveTo(x, y); else { g.lineTo(x, Yp(at(h[i - 1][1], k))); g.lineTo(x, y) } })
      g.strokeStyle = k === 2 ? C('#c4c6c7') : k === 3 ? C('#1ab4ac') : eco.outcome(k); g.lineWidth = k === 2 || k === 3 ? 1.5 : 1.2; g.stroke()
    }
    if (keyData) {
      for (const bb of all) for (const m of bb.meetings) {
        const tt = Date.parse(m.decision + 'T12:00:00Z') / 1000
        if (tt < t0 || tt > t1) continue
        const x = X(tt)
        g.setLineDash([2, 3]); g.strokeStyle = C('#e0a050'); g.beginPath(); g.moveTo(x, pl.y); g.lineTo(x, pl.y + pl.h); g.stroke(); g.setLineDash([])
        g.font = font.mono(8, 700); g.fillStyle = C('#e0a050'); g.textAlign = 'center'; g.fillText(bb.shownCode, x, pl.y - 3); g.textAlign = 'left'
      }
    }
    // x ticks
    const d0 = new Date(t0 * 1000), d1 = new Date(t1 * 1000)
    const days = Math.max(1, (d1.getTime() - d0.getTime()) / 864e5)
    const every = days > 60 ? 14 : days > 20 ? 4 : days > 8 ? 2 : 1
    g.font = font.mono(10); g.fillStyle = C('#6a6961'); g.textAlign = 'center'
    let lastR = -1e9
    for (let d = new Date(d0.getFullYear(), d0.getMonth(), d0.getDate() + 1); d <= d1; d.setDate(d.getDate() + 1)) {
      const doy = Math.floor((d.getTime() - new Date(d.getFullYear(), 0, 0).getTime()) / 864e5)
      const dim = new Date(d.getFullYear(), d.getMonth() + 1, 0).getDate()
      if (d.getDate() !== 1 && (doy % every !== 0 || dim - d.getDate() < 2)) continue
      const x = X(d.getTime() / 1000)
      if (x - 15 < lastR) continue
      g.fillText(d.getDate() === 1 ? new Intl.DateTimeFormat(locale(), { month: 'short' }).format(d) : String(d.getDate()), x, pl.y + pl.h + 20)
      lastR = x + 15
    }
    g.textAlign = 'left'
    if (mouse && mouse.x >= pl.x && mouse.x <= pl.x + pl.w && mouse.y >= pl.y && mouse.y <= pl.y + pl.h) {
      let best = 0, bd = 1e9
      h.forEach(([tt], i) => { const d = Math.abs(X(tt) - mouse.x); if (d < bd) { bd = d; best = i } })
      const x = X(h[best][0])
      g.setLineDash([4, 3]); g.strokeStyle = 'rgba(255,255,255,0.75)'; g.beginPath(); g.moveTo(x, pl.y); g.lineTo(x, pl.y + pl.h); g.moveTo(pl.x, mouse.y); g.lineTo(pl.x + pl.w, mouse.y); g.stroke(); g.setLineDash([])
      for (let k = 0; k < 5; k++) { g.beginPath(); g.arc(x, Yp(at(h[best][1], k)), 3, 0, Math.PI * 2); g.fillStyle = C('#f5f2eb'); g.fill(); g.strokeStyle = k === 2 ? C('#c4c6c7') : eco.outcome(k); g.lineWidth = 1.5; g.stroke() }
      const yv = (((pl.y + pl.h - mouse.y) / pl.h) * 100).toFixed(1) + '%'
      g.font = font.sans(13); const yw = g.measureText(yv).width + 12
      g.fillStyle = C('#3d3303'); g.beginPath(); g.roundRect(pl.x - 4 - yw, mouse.y - 11, yw, 22, 2); g.fill()
      g.fillStyle = C('#ede6d4'); g.textAlign = 'center'; g.fillText(yv, pl.x - 4 - yw / 2, mouse.y + 5); g.textAlign = 'left'
    }
  }, [h, keyData, mouse?.x, mouse?.y, all])
  const tipText = (() => {
    if (!mouse || h.length < 2) return null
    const { pl, t0, t1 } = geo.current
    if (mouse.x < pl.x || mouse.x > pl.x + pl.w || mouse.y < pl.y || mouse.y > pl.y + pl.h) return null
    let best = 0, bd = 1e9
    h.forEach(([tt], i) => { const d = Math.abs(pl.x + ((tt - t0) / (t1 - t0)) * pl.w - mouse.x); if (d < bd) { bd = d; best = i } })
    const d = new Date(h[best][0] * 1000)
    const head = new Intl.DateTimeFormat(locale(), { day: '2-digit', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit', hour12: false }).format(d)
    return [head, ...[0, 1, 2, 3, 4].map((k) => `${bucketName(k)}  ${(at(h[best][1], k) * 100).toFixed(1)}%`)].join('\n')
  })()
  return (
    <div className="rates-odds">
      <div className="rates-chips">
        <Tip text={t('economy', 'Marks the policy decisions of the 8 central banks inside the window.')}>
          <button className={`key ${keyData ? 'on' : ''}`} onClick={() => setKeyData(!keyData)}><i /><i /><i />{keyData ? t('economy', 'KEY DATA ON') : t('economy', 'KEY DATA OFF')}</button>
        </Tip>
        {b.path.map((p, i) => (
          <button key={i} className={`chip ${i === chip ? 'on' : ''}`} onClick={() => setChip(i)}>{shortDate(p.meeting.decision).toUpperCase()}</button>
        ))}
      </div>
      <div className="rates-canvas-box"><canvas ref={ref} className="rates-canvas"
        onMouseMove={(e) => { const r = e.currentTarget.getBoundingClientRect(); setMouse({ x: e.clientX - r.left, y: e.clientY - r.top, cx: e.clientX, cy: e.clientY }) }}
        onMouseLeave={() => setMouse(null)} /></div>
      {tipText && mouse && <TipBox x={mouse.cx} y={mouse.cy}>{tipText}</TipBox>}
    </div>
  )
}

function Committees({ banks, selected, S, W }: { banks: Bank[]; selected: string; S: number; W: number }) {
  let xH = 290 * S, xM = 403 * S, xD = 490 * S, xV = 820 * S, xS = 1025 * S
  const xR = W - 10
  if (S < 0.95) { xH = Math.max(290 * S, 200); xM = xH + 122; xD = xM + 104; const rest = xR - 75 - xD; xV = xD + rest * 0.46; xS = xV + Math.max(rest * 0.17, 80) }
  const dmy = (d: string | null) => (d ? new Intl.DateTimeFormat(locale(), { month: 'short', day: 'numeric', year: 'numeric', timeZone: 'UTC' }).format(new Date(d + 'T12:00:00Z')) : '—')
  return (
    <div className="rates-comm">
      <div className="rates-comm-row head" style={{ height: 26 }}>
        <span style={{ left: 9 }}>{t('economy', 'BANK · COMMITTEE')}</span><span style={{ left: xH }}>{t('economy', 'HEAD')}</span>
        <span style={{ left: xM }}>{t('economy', 'MEETING')}</span><span style={{ left: xD }}>{t('economy', 'DECISION')}</span>
        <span style={{ left: xV }}>{t('economy', 'VOTE')}</span><span style={{ left: xS }}>{t('economy', 'DISSENT')}</span>
        <span style={{ right: 10 }}>{t('economy', 'SOURCE')}</span>
      </div>
      {banks.map((b) => {
        const ds = b.decisions.slice(0, 2)
        return (
          <div key={b.id} className={`rates-comm-row ${b.id === selected ? 'sel' : ''}`} style={{ height: Math.max(2, ds.length) * 38 }}>
            <span className="bn" style={{ left: 9, top: 8 }}>{trData(b.name)}</span>
            <span className="cm" style={{ left: 9, top: 28 }}>{trData(b.committee)}</span>
            <span className="cn" style={{ left: 9, top: 42, width: xH - 30 }}>{trData(b.committeeNote)}</span>
            <span className="ht" style={{ left: xH, top: 9 }}>{trData(b.headTitle)}</span>
            <span className="hd" style={{ left: xH, top: 22 }}>{b.head}</span>
            {!ds.length && <><span className="md" style={{ left: xM, top: 12 }}>—</span><span className="dt" style={{ left: xD, top: 12 }}>{t('economy', 'No decision read yet')}</span></>}
            {ds.map((d, i) => {
              const vote = d.vote || (b.id === 'ECB' ? t('economy', 'Not published') : '—')
              return (
                <div key={i} className="rates-dec" style={{ top: i * 38, left: xM - 6 }}>
                  <span className="md" style={{ left: 6 }}>{dmy(d.date)}</span>
                  <Tip text={d.text}><span className="dt" style={{ left: xD - xM + 6, width: xV - xD - 16 }}>{d.text || '—'}</span></Tip>
                  <span className="vt" style={{ left: xV - xM + 6 }}>{vote}{d.unanimous && d.vote !== t('economy', 'Unanimous') ? <em>{t('economy', 'unanimous')}</em> : null}</span>
                  <Tip text={d.dissent}><span className="ds" style={{ left: xS - xM + 6, width: xR - xS - 80 }}>{d.dissent || '—'}</span></Tip>
                  <a className="lk" style={{ right: 10 }} onClick={() => openWebLink(d.url || b.officialUrl)}>{t('economy', 'Official ↗')}</a>
                </div>
              )
            })}
          </div>
        )
      })}
    </div>
  )
}


