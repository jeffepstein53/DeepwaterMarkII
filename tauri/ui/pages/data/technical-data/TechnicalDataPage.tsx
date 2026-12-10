// Data › Technical data (the Qt app's pages/data/TechnicalDataPage): what technical-data.sqlite holds — the pairs recorded
// (added, set and removed here: PairDialog), the collection of each timeframe of the pair picked (bars, period, holes,
// indicators, what runs now), the archives it records, the last bars of a timeframe with every indicator as stored, and
// the order flow panel. Reads dw-data technicaldata; nothing here computes or downloads.
// Hooks: DW_TECHNICALDATA_PAIR (BINANCE:ETHUSDT), DW_TECHNICALDATA_TF (1m … 1W or its index), DW_TECHNICALDATA_DIALOG (new | a pair),
// DW_TECHNICALDATA_STEPS: steps as a user would do them ("pick:BINANCE:ETHUSDT;waitfor:complete:90000;dump:/tmp/td.txt;
//   pause;dump:/tmp/td.txt;cancel;wait:3000;resume;pauseall;resumeall;tf:1D;fptab:live/perp;shot:/tmp/td.png;quit"), as the
//   Qt app's: "dump:<file>" appends what the page shows to that file (dw-data technicaldata.stepsDump; "dump" alone: the
//   console), "shot:<file>" saves the window (the app: technicaldata.stepsShot, macOS; the browser: tools/shot.mjs takes
//   it on the "[dw-shot] <file>" console line), "quit" ends the app (the browser: "[dw-quit]", tools/shot.mjs ends).
import { useEffect, useMemo, useRef, useState } from 'react'
import '../data.css'
import { call, inTauri } from '../../../core/ipc'
import { hook, useEvent, useInterval, usePageActive } from '../../../core/page'
import { get, set } from '../../../core/settings'
import { lang } from '../../../core/i18n'
import { pal } from '../../../core/theme'
import { Panel, PillBar, Tip } from '../../../kit'
import { TIMEFRAMES, binanceSymbol, tdBars, tdCancelPair, tdSetAllPaused, tdSetPaused, tdView, type Bars, type View } from '../../../api/technicaldata'
import { ArchivesView, CollectionView } from './Collection'
import { FootprintPanel, modesOf } from './FootprintPanel'
import { Confirm, PairDialog } from './PairDialog'
import { footprintState, int, num, stateOf, tr, trn, when } from './common'
import { instruments } from '../../../core/quotes'
import { useLinked } from '../../../widgets/links'

// The order flow panel's minimum height in the two-column layout: the Qt FootprintPanel's minimumSizeHint, which its
// QVBoxLayout honours before the 1:1 stretch (measured at 1600x640: Last bars 214 px, Order flow 278 px). Taller
// windows split the column 1:1, as both apps do.
const FP_MIN_H = 278
const FIXED = ['time (UTC)', 'open', 'high', 'low', 'close', 'volume', 'trades', 'taker buy %']

function BarsTable({ bars }: { bars: Bars | null }) {
  const p = pal()
  if (!bars) return <div className="td-table" />
  const fx = bars.forex
  const ind = new Map<number, (number | boolean | null)[]>()
  for (const r of bars.ind) ind.set(r[0] as number, r)
  const rows = [...bars.bars].reverse() // newest first
  const cols = bars.columns
  const dec = (col: string, v: number) => {
    const level = Math.abs(v) < 50 // forex prices and their averages: five decimals
    return col === 'obv' ? 1 : col.startsWith('rsi') || col.startsWith('stoch') || col.startsWith('adx') || col.startsWith('di_') || col === 'bb_width' ? 2 : col === 'bb_pb' ? 4 : fx && level ? 5 : 2
  }
  const warmTip = tr('Warm-up: among the first %1 bars, long averages are not settled yet', bars.warmup)
  return (
    <div className="td-table">
      <table>
        <thead><tr>{FIXED.map((h, i) => <th key={h} className={i === 0 ? 'r frozen' : undefined}>{tr(h)}</th>)}{cols.map((c) => <th key={c}>{c}</th>)}</tr></thead>
        <tbody>
          {rows.map((k) => {
            const r = ind.get(k[0])
            const warm = !!r?.[1]
            return (
              <tr key={k[0]}>
                <td className="l frozen" style={{ color: p.textDim }}>{when(k[0], bars.tf)}</td>
                <td>{num(k[1], fx ? 5 : 2)}</td><td>{num(k[2], fx ? 5 : 2)}</td><td>{num(k[3], fx ? 5 : 2)}</td>
                <td style={{ color: k[4] >= k[1] ? p.up : p.down }}>{num(k[4], fx ? 5 : 2)}</td>
                <td>{num(k[5], fx ? 2 : 3)}</td>
                <td>{fx ? '—' : int(k[7])}</td>
                <td>{!fx && k[5] > 0 ? num((k[8] / k[5]) * 100, 1) : '—'}</td>
                {cols.map((c, i) => {
                  const v = r ? (r[2 + i] as number | null) : undefined
                  const text = r ? (v == null ? '—' : num(v, dec(c, v))) : '…'
                  const td = <td key={c} style={{ color: warm ? p.textMute : p.text }}>{text}</td>
                  return warm ? <Tip key={c} text={warmTip}>{td}</Tip> : td
                })}
              </tr>
            )
          })}
        </tbody>
      </table>
    </div>
  )
}

export default function TechnicalDataPage() {
  const active = usePageActive()
  const [market, setMarket] = useState(() => hook('DW_TECHNICALDATA_PAIR') ?? get<string>('technicaldata.pair', ''))
  const [view, setView] = useState<View | null>(null)
  const [tfName, setTfName] = useState(() => {
    const h = hook('DW_TECHNICALDATA_TF')
    if (h) return TIMEFRAMES.find((x) => x.name === h)?.name ?? TIMEFRAMES[Number(h)]?.name ?? '1h'
    return '1h'
  })
  const [bars, setBars] = useState<Bars | null>(null)
  const [deleting, setDeleting] = useState('')
  const [dialog, setDialog] = useState<string | null>(() => { const d = hook('DW_TECHNICALDATA_DIALOG'); return d == null ? null : d === 'new' ? '' : d })
  const [askCancel, setAskCancel] = useState(false)
  const [fpTab, setFpTab] = useState<{ id: string; n: number } | null>(null) // the order flow tab the steps hook picks
  const [width, setWidth] = useState(1600)
  const [vh, setVh] = useState(966)
  const root = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const el = root.current!
    const ro = new ResizeObserver(() => { setWidth(el.clientWidth); setVh(el.clientHeight) })
    ro.observe(el)
    return () => ro.disconnect()
  }, [])
  const phone = width < 700
  // one column below the two columns' own width (Qt: max(960, twoColWidth()), about 1,090 px, 1,160 in French)
  const oneCol = width < (lang() === 'fr' ? 1160 : 1090)
  const scroll = oneCol || vh < 420

  // only the latest read applies: one asked before a pair switch, landing after it, would bring the old pair back
  const viewReq = useRef(0)
  const refresh = () => {
    const n = ++viewReq.current
    tdView(market).then((v) => {
      if (n !== viewReq.current) return
      // the store's pairs (the one picked kept, else the one saved, else the first)
      if (!v.pairs.some((x) => x.market === market) && v.pairs.length) { setMarket(v.pairs[0].market); return }
      setView(v)
    }).catch(() => {})
  }
  useEffect(() => { if (active) refresh() }, [active, market])
  useInterval(refresh, 1500) // at most every 1.5 s while visible: the collector writes several pages a second
  useEvent<{ kind: string }>('technicaldata', (e) => { if (active && (e.kind === 'pairs' || e.kind === 'paused')) { setDeleting(''); refresh() } })

  const spec = view?.spec
  const tfs = TIMEFRAMES.filter((x) => spec?.timeframes.includes(x.seconds))
  const tfNames = tfs.map((x) => x.name)
  const tfIdx = Math.max(0, tfNames.indexOf(tfName) >= 0 ? tfNames.indexOf(tfName) : tfNames.indexOf('1h'))
  const tf = tfs[tfIdx]?.seconds ?? 3600
  const barsRev = view?.rows.find((r) => r.seconds === tf)?.rev ?? 0
  useEffect(() => {
    if (!market || !active) return
    let live = true
    tdBars(market, tf, 300).then((b) => { if (live) setBars(b) }).catch(() => { if (live) setBars(null) })
    return () => { live = false }
  }, [market, tf, barsRev, active])

  const pick = (m: string) => { setMarket(m); set('technicaldata.pair', m) }
  // on a custom tab, shared with the widgets linked to it by instrument (widgets/links.ts): a recorded pair as the
  // instruments list names it (DUKASCOPY:EURUSD is EURUSD, BINANCE:BTCUSDT is BTCUSD); one not recorded is turned down,
  // one received before the pairs are read waits for them
  const [known, setKnown] = useState<Map<string, string>>(new Map())
  useEffect(() => { instruments().then((l) => setKnown(new Map(l.map((i) => [i.symbol, i.category])))).catch(() => {}) }, [])
  const symOf = (m: string) => {
    if (m.startsWith('DUKASCOPY:')) { const s = m.slice(10); return known.get(s) === 'Forex' ? s : '' }
    if (m.startsWith('BINANCE:') && m.endsWith('USDT')) { const s = m.slice(8, -1); return known.get(s) === 'Crypto' ? s : '' }
    return ''
  }
  const marketOf = (s: string) => (view?.pairs ?? []).map((x) => x.market).find((m) => symOf(m) === s) ?? ''
  const waiting = useRef('')
  const loaded = !!view && known.size > 0
  const [, pickLinked] = useLinked('instrument', [symOf(market), (s: string) => { const m = marketOf(s); if (m) pick(m); else if (!loaded) waiting.current = s }],
    (s) => (!loaded || marketOf(s) ? s : null))
  useEffect(() => {
    if (!loaded || !waiting.current) return
    const m = marketOf(waiting.current)
    waiting.current = ''
    if (m && m !== market) pick(m)
  }, [loaded, view])
  // the pair picked in the bar: sent when it has an instrument of the list, else only picked
  const pickPair = (m: string) => { const s = symOf(m); if (s && marketOf(s) === m) pickLinked(s); else pick(m) }
  const v = view
  const fx = !!v?.forex
  const paused = !!v?.paused
  const note = !v ? '' : paused
    ? (v.allPaused ? tr('The whole collection is paused (▶ RESUME ALL at the top). What is stored stays; nothing is downloaded until it is resumed, even after Deepwater opens again.')
      : v.cancelled ? tr('This pair\'s collection was cancelled: what it had downloaded is deleted. ▶ START AGAIN collects it from its first day.')
        : tr('This pair\'s collection is paused. What is stored stays; ▶ RESUME goes on from where it stopped.'))
    : !v.collecting ? (fx ? tr('Not collecting: the collection starts 20 s after Deepwater opens (never in a test profile), unless Dukascopy is turned off in Sources.')
      : tr('Not collecting: the collection starts 20 s after Deepwater opens (never in a test profile), unless Binance is turned off in Sources.'))
      : fx ? tr('Dukascopy answers slowly (about 15 s a file, two at once, often refusing for a while): the hours come first, a monthly file each, then the minute files that 5m and 15m are made of, a day each, over days for a history from 2003. The pairs take turns. A holiday stays listed as a hole; weekends are not holes.')
        : tr('Bars are only stored once closed. A hole the exchange never filled stays listed.')
  const summary = !v ? '' : !market ? tr('No pair recorded: add one with + PAIR.')
    : [`${market}  ·  ${fx ? tr('Dukascopy, bid prices') : tr('Binance spot')}`, spec?.start ? tr('from %1', when(spec.start, 86400)) : tr('from its first day'),
      trn('%n timeframe(s)', spec?.timeframes.length ?? 0), trn('%n indicator column(s)', v.columns)].join('  ·  ')
  const jobs = [...(deleting ? [deleting] : []), ...(v?.jobs ?? [])]
  const busy = !!v?.busy
  const pauseBtn = (
    <Tip text={v?.cancelled ? tr('Collect this pair again from its first day') : v?.pairPaused ? tr('Collect this pair again, from where it stopped') : tr('Stop collecting this pair for now; what is stored stays (kept when Deepwater opens again)')}>
      <button className="td-btn" disabled={!market || busy} onClick={() => tdSetPaused(market, !v?.pairPaused).then(refresh)}>
        {v?.cancelled ? tr('▶ START AGAIN') : v?.pairPaused ? tr('▶ RESUME') : tr('⏸ PAUSE')}
      </button>
    </Tip>
  )
  const buttons = <>
    {pauseBtn}
    <Tip text={tr('Stop this pair\'s collection and delete what it downloaded; the pair stays, paused and empty')}>
      <button className="td-btn" disabled={!market || !!v?.cancelled || busy} onClick={() => setAskCancel(true)}>{tr('CANCEL')}</button>
    </Tip>
    <Tip text={tr('Timeframes, first day and indicators of this pair; remove it')}>
      <button className="td-btn" disabled={!market || busy} onClick={() => setDialog(market)}>{tr('SETTINGS')}</button>
    </Tip>
    <Tip text={tr('Record another pair (Binance spot crypto, or a forex major from Dukascopy): its timeframes, first day and indicators')}>
      <button className="td-btn" onClick={() => setDialog('')}>{tr('+ PAIR')}</button>
    </Tip>
  </>
  const pairs = v?.pairs ?? []
  const left = (
    <Panel title={tr('Collection')} className="td-left" right={phone ? null : buttons}
      info={tr('Closed bars of each pair you record: its timeframes, from its first day or a day you choose, and its indicators (SETTINGS; + PAIR for another). Crypto: Binance\'s public klines, caught up at launch and kept up every minute; a hole is asked for once more, what stays is the exchange\'s own outage. Forex: Dukascopy\'s bid prices, the day cut at 17:00 New York; Dukascopy publishes a day once it is over, so the newest bars are yesterday\'s; no bar on weekends. Indicators are Charts\' engine, on each series\' whole history.')}>
      {phone ? <div className="td-tools">{buttons}</div> : null}
      {pairs.length ? <PillBar items={pairs.map((x) => x.label)} current={Math.max(0, pairs.findIndex((x) => x.market === market))} onChange={(i) => pickPair(pairs[i].market)} px={phone ? 14 : 11} /> : null}
      <div className="td-market">{summary}</div>
      {market && v ? <CollectionView rows={v.rows} collecting={v.collecting} /> : null}
      {v?.archives.length ? <ArchivesView rows={v.archives} collecting={v.archiveCollecting} /> : null}
      <div className="td-jobs">{jobs.join('\n')}</div>
      <div className="td-note">{note}</div>
      <div style={{ flex: 1 }} />
    </Panel>
  )
  const hasFp = !!spec && modesOf(market, spec).length > 0
  const tfBar = <PillBar items={tfNames} current={tfIdx} onChange={(i) => setTfName(tfNames[i])} px={phone ? 14 : 11} />
  const rightH = oneCol ? Math.min(Math.max(vh - 40, 360), 480) : undefined
  const fpH = oneCol ? (phone ? Math.min(Math.max(vh, 560), 760) : Math.min(Math.max(vh + 60, 420), 560)) : undefined
  const right = (
    <div className="td-rightcol">
      <Panel title={tr('Last bars')} right={phone ? null : tfBar} style={rightH ? { height: rightH, flex: 'none' } : { flex: 1 }}
        info={tr('The newest 300 bars of the timeframe as stored, newest first, with every indicator. Taker buy % is the share of the volume bought by market orders. Greyed values are in the warm-up.')}>
        {phone ? <div>{tfBar}</div> : null}
        <BarsTable bars={market ? bars : null} />
      </Panel>
      {hasFp && spec ? <FootprintPanel market={market} spec={spec} rev={v?.archiveRev ?? 0} phone={phone} liveStarted={!!v?.liveStarted} tab={fpTab} style={fpH ? { height: fpH, flex: 'none' } : { flex: 1, minHeight: FP_MIN_H }} /> : null}
    </div>
  )
  const status = v ? tr('technical-data.sqlite · %1 MB', num(v.fileBytes / 1e6, 0)) : ''
  const pauseAll = (
    <Tip text={tr('Every pair\'s collection, crypto and forex; kept when Deepwater opens again')}>
      <button className="td-btn" onClick={() => tdSetAllPaused(!v?.allPaused).then(refresh)}>{v?.allPaused ? tr('▶ RESUME ALL') : tr('⏸ PAUSE ALL')}</button>
    </Tip>
  )
  const existing = useMemo(() => pairs.map((x) => x.market), [pairs])

  // ---- test steps (DW_TECHNICALDATA_STEPS)
  const live = useRef({ v, market, deleting, refresh, pick, summary, note })
  live.current = { v, market, deleting, refresh, pick, summary, note }
  useEffect(() => {
    const h = hook('DW_TECHNICALDATA_STEPS')
    if (!h) return
    const steps = h.split(';').map((x) => x.trim()).filter(Boolean)
    let no = 0, waitFrom = 0, stopped = false
    // what the page shows, in the Qt app's dump format (TechnicalDataPage::dump)
    const dump = async (file: string) => {
      const { v: w, market: m, deleting: del, summary: sum, note: nt } = live.current
      if (!w) return
      const btn = (text: string, on: boolean) => `"${text}"${on ? '' : '(off)'}`
      const out = [`== step ${no}  pair=${m}`, `pills: ${w.pairs.map((x) => x.label).join(' | ')}`,
        `buttons: ${btn(w.cancelled ? tr('▶ START AGAIN') : w.pairPaused ? tr('▶ RESUME') : tr('⏸ PAUSE'), !!m && !w.busy)} ${btn(tr('CANCEL'), !!m && !w.cancelled && !w.busy)} ${btn(tr('SETTINGS'), !!m && !w.busy)} all=${btn(w.allPaused ? tr('▶ RESUME ALL') : tr('⏸ PAUSE ALL'), true)}`,
        `summary: ${sum}`]
      for (const r of w.rows) out.push(`row ${r.tf} bars=${r.state.count} state="${stateOf(r, w.collecting)[0]}"`)
      for (const r of w.archives) out.push(`archive ${r.kind} days=${r.stored}/${r.wanted} missing=${r.missing} bytes=${r.bytes} state="${footprintState(r, w.archiveCollecting)[0]}"`)
      out.push(`note: ${nt}`)
      const jobs = [...(del ? [del] : []), ...w.jobs]
      if (jobs.length) out.push(`jobs: ${jobs.join(' / ')}`)
      if (file) await call('technicaldata.stepsDump', { file, text: out.join('\n') + '\n' })
      else console.info('[DW_TECHNICALDATA_STEPS]\n' + out.join('\n'))
    }
    const step = async () => {
      if (stopped || !steps.length) return
      const st = steps.shift()!
      const i = st.indexOf(':')
      const cmd = i < 0 ? st : st.slice(0, i), arg = i < 0 ? '' : st.slice(i + 1)
      const { v: w, market: m } = live.current
      let delay = 400
      try {
        if (cmd === 'wait') delay = Number(arg) || 0
        else if (cmd === 'pick') live.current.pick(arg)
        else if (cmd === 'tf') { if (TIMEFRAMES.some((x) => x.name === arg)) setTfName(arg) }
        else if ((cmd === 'pause' || cmd === 'resume') && m && !w?.busy) await tdSetPaused(m, !w?.pairPaused)
        else if (cmd === 'cancel' && m && !w?.cancelled && !w?.busy) await tdCancelPair(m)
        else if (cmd === 'pauseall' || cmd === 'resumeall') await tdSetAllPaused(!w?.allPaused)
        else if (cmd === 'fptab') setFpTab({ id: arg, n: no })
        else if (cmd === 'dump') { live.current.refresh(); await new Promise((r) => setTimeout(r, 300)); await dump(arg) }
        else if (cmd === 'shot') { if (inTauri) await call('technicaldata.stepsShot', { file: arg }); else console.info(`[dw-shot] ${arg}`) }
        else if (cmd === 'quit') { if (inTauri) await call('technicaldata.stepsQuit', {}); else console.info('[dw-quit]'); return }
        else if (cmd === 'waitfor') { // waitfor:<text in every row's state>:<ms>
          const j = arg.lastIndexOf(':')
          const want = arg.slice(0, j), ms = Number(arg.slice(j + 1))
          if (!waitFrom) waitFrom = Date.now()
          const rows = live.current.v?.rows ?? []
          const all = rows.length > 0 && rows.every((r) => stateOf(r, !!live.current.v?.collecting)[0].includes(want))
          if (!all && Date.now() - waitFrom < ms) { steps.unshift(st); setTimeout(step, 500); return }
          waitFrom = 0
        }
      } catch { /* the next step all the same */ }
      no++
      setTimeout(() => { live.current.refresh(); step() }, delay)
    }
    const t = setTimeout(step, 1500)
    return () => { stopped = true; clearTimeout(t) }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])
  return (
    <div ref={root} className={`td-page${scroll ? ' scroll' : ''}${oneCol ? ' onecol' : ''}${phone ? ' phone' : ''}`}>
      <div className="td-content">
        <div className="td-head">
          <span className="td-title">{tr('TECHNICAL DATA')}</span>
          {!oneCol ? <span className="td-sub">{tr('market bars of the pairs you record, with their indicators')}</span> : null}
          <span style={{ flex: 1 }} />
          {!oneCol ? <span className="td-status">{status}</span> : null}
          {pauseAll}
        </div>
        {oneCol ? <div className="td-head2"><span className="td-sub">{tr('market bars of the pairs you record, with their indicators')}</span><span className="td-status">{status}</span></div> : null}
        <div className="td-body">{left}{right}</div>
      </div>
      {dialog != null ? (
        <PairDialog market={dialog} phone={phone} existing={existing} onClose={() => setDialog(null)}
          onDone={(m, saving) => {
            if (saving) { setDeleting(tr('Writing the pair\'s changes (and deleting what is no longer recorded)…')); return }
            setDeleting(''); if (m && pairs.some((x) => x.market === m) || dialog === '') pick(m); refresh()
          }} />
      ) : null}
      {askCancel ? (
        <Confirm title={tr('Cancel %1\'s collection?', binanceSymbol(market))}
          text={tr('The collection of %1 stops and everything it downloaded is deleted (%2 bars and their indicators). The pair stays in the list, paused and empty: RESUME starts it again from its first day.',
            binanceSymbol(market), int(v?.rows.reduce((a, r) => a + r.state.count, 0) ?? 0))}
          yes={tr('Stop and delete')} no={tr('Keep')}
          onNo={() => setAskCancel(false)}
          onYes={() => {
            setAskCancel(false)
            setDeleting(tr('Deleting what %1\'s collection downloaded…', binanceSymbol(market)))
            tdCancelPair(market).then(() => { setDeleting(''); refresh() })
          }} />
      ) : null}
    </div>
  )
}
