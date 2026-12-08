// The US economy widgets (category "useconomy", registered in ./index.ts). Texts: context "widgets".
//   UsEconomyWidget  about 60 FRED series in nine sections (sentiment, growth, inflation, employment, rates, housing,
//                    consumer, liquidity, global): the latest reading of each, its change, its history on a click.
//                    Needs the user's free FRED API key (Sources).
//   CryptoWidget     the crypto Fear & Greed index and its history (Alternative.me), the total market value and
//                    bitcoin's dominance (CoinGecko), the altcoin season index computed here from Binance's daily closes
import { useMemo, useState } from 'react'
import { useRpc } from '../../core/page'
import { pal, alpha } from '../../core/theme'
import { date } from '../../core/format'
import { Panel, PillBar } from '../../kit'
import type { FredCatalog, FredObs, FredSeries, CryptoSentiment } from '../../api/equities'
import type { WidgetProps } from '../registry'
import { LineChart, Gauge, BarChart } from '../common/charts'
import { tw, fin, money, compactNum, signedPct, fixed, signCls, isoDay, useWidgetSetting, useDaily, Msg, KeyNotice } from '../common/util'

// ================================================================================================ FRED
/** The series as shown: its level in the catalog's unit, its change on a year earlier, or its change on the previous value. */
export function transform(s: FredSeries, pts: [string, number][]): [number, number][] {
  const raw = pts.map(([d, v]) => [isoDay(d), v * s.scale] as [number, number])
  if (s.show === 'level') return raw
  if (s.show === 'diff') return raw.slice(1).map(([t, v], i) => [t, v - raw[i][1]])
  // yoy: against the last value at least 365 days before
  const out: [number, number][] = []
  let j = 0
  for (const [t, v] of raw) {
    while (j + 1 < raw.length && raw[j + 1][0] <= t - 365 * 86400_000 + 3 * 86400_000) j++
    if (raw[j][0] <= t - 360 * 86400_000 && raw[j][1]) out.push([t, (v / raw[j][1] - 1) * 100])
  }
  return out
}
export function fmtSeries(s: FredSeries, v: number | null | undefined): string {
  if (!fin(v)) return '—'
  if (s.show === 'yoy') return `${fixed(v, 1)}%`
  if (s.show === 'diff') return `${v > 0 ? '+' : v < 0 ? '−' : ''}${compactNum(Math.abs(v), 1)}`
  if (s.unit === 'pct') return `${fixed(v, 2)}%`
  if (s.unit === 'usd') return Math.abs(v) >= 1e4 ? money(v, 2) : `$${fixed(v, 2)}`
  return Math.abs(v) >= 1e4 ? compactNum(v, 2) : fixed(v, Math.abs(v) < 10 ? 2 : 1)
}
const SECTIONS: Record<string, string> = { sentiment: 'SENTIMENT', growth: 'GROWTH', inflation: 'INFLATION', employment: 'EMPLOYMENT', rates: 'RATES',
  housing: 'HOUSING', consumer: 'CONSUMER', liquidity: 'LIQUIDITY', global: 'GLOBAL' }
const RANGES: [string, number][] = [['1Y', 365], ['3Y', 1095], ['5Y', 1826], ['10Y', 3653]]
const USECON_INFO = 'US economic series from FRED (Federal Reserve Bank of St. Louis), each from its own agency (BEA, BLS, Census, the Fed, Treasury…), as published: a series updates when its agency releases it.\n'
  + 'Each card: the latest reading (or its change on a year earlier for price indexes and activity, or the month\'s change for payrolls), the change on the previous reading and its date. Click a card for its history.'
export function UsEconomyWidget({ w, h }: WidgetProps) {
  const [sec, setSec] = useWidgetSetting('section', 'sentiment')
  const [pick, setPick] = useWidgetSetting<string>('series', '')
  const [range, setRange] = useWidgetSetting('range', 2)
  const cat = useRpc<FredCatalog>('fred.catalog', {}, [])
  const list = useMemo(() => (cat.data?.series ?? []).filter((s) => s.section === sec), [cat.data, sec])
  const ids = list.map((s) => s.id)
  const obs = useRpc<FredObs[]>(cat.data?.status === 'ok' && ids.length ? 'fred.series' : null, { ids }, [ids.join(',')], 3 * 3600_000)
  const shown = useMemo(() => list.map((s) => {
    const o = obs.data?.find((x) => x.id === s.id)
    const pts = o ? transform(s, o.points) : []
    return { s, o, pts, last: pts.at(-1), prev: pts.at(-2) }
  }), [list, obs.data])
  const sel = shown.find((x) => x.s.id === pick) ?? shown[0]
  if (cat.data && cat.data.status !== 'ok') return (
    <Panel className="wq" title={tw('US economy')} info={tw(USECON_INFO)}>
      {cat.data.status === 'disabled' ? <Msg>{tw('FRED is switched off in Sources.')}</Msg> : (
        <KeyNotice title={tw('A free FRED API key')} link="https://fredaccount.stlouisfed.org/apikeys" linkLabel="fredaccount.stlouisfed.org"
          lines={[tw('This widget reads about 60 US series from FRED, the St. Louis Fed\'s economic database. FRED\'s API needs a free personal key:'),
            tw('1. Create a free account on fredaccount.stlouisfed.org, then open API Keys and request a key (it is given at once).'),
            tw('2. In Sources › Federal Reserve Bank of St. Louis (FRED API), paste the 32-character key.')]} />
      )}
    </Panel>
  )
  const cutoff = Date.now() - (RANGES[range]?.[1] ?? 1826) * 86400_000
  const cardsH = Math.ceil(shown.length / Math.max(1, Math.floor((w - 24) / 198))) * 76
  return (
    <Panel className="wq" title={tw('US economy')} info={tw(USECON_INFO)}>
      <PillBar variant="underline" px={10} items={(cat.data?.sections ?? Object.keys(SECTIONS)).map((k) => tw(SECTIONS[k] ?? k))}
        current={Math.max(0, (cat.data?.sections ?? Object.keys(SECTIONS)).indexOf(sec))} onChange={(i) => { setSec((cat.data?.sections ?? Object.keys(SECTIONS))[i]); setPick('') }} />
      {!cat.data || (!obs.data && !obs.error) ? <Msg>{cat.error || tw('Loading…')}</Msg> : obs.error ? <Msg>{obs.error}</Msg> : (
        <div className="wq-scroll">
          <div className="wq-cards">
            {shown.map(({ s, o, last, prev }) => (
              <div key={s.id} className={`wq-card${sel?.s.id === s.id ? ' sel' : ''}`} onClick={() => setPick(s.id)} title={tw(s.note)}>
                <div className="t">{tw(s.title)}</div>
                <div className="v">{o?.error ? <span className="wq-note warn">{o.error}</span> : fmtSeries(s, last?.[1])}</div>
                <div className={`c ${signCls(last && prev ? last[1] - prev[1] : null, 1e-9)}`}>{last && prev ? `${last[1] - prev[1] >= 0 ? '▲' : '▼'} ${s.show === 'level' && s.unit !== 'pct' ? fmtSeries(s, Math.abs(last[1] - prev[1])) : fixed(Math.abs(last[1] - prev[1]), 2)}` : ''}</div>
                <div className="d">{last ? date(last[0], { day: '2-digit', month: 'short', year: 'numeric' }) : ''} · {s.id}</div>
              </div>
            ))}
          </div>
          {sel && sel.pts.length ? (
            <div style={{ marginTop: 10 }}>
              <div className="wq-row between">
                <div><b className="wq-title">{tw(sel.s.title)}</b> <span className="wq-note">{tw(sel.s.note)}</span></div>
                <PillBar variant="boxed" px={10} items={RANGES.map((r) => r[0])} current={range} onChange={setRange} />
              </div>
              <LineChart area height={Math.max(140, h - cardsH - 150)} fmt={(v) => fmtSeries(sel.s, v)} zero={sel.s.show !== 'level' || sel.s.id.startsWith('T10Y') || sel.s.id === 'STLFSI4' || sel.s.id === 'NFCI' || sel.s.id === 'CFNAI'}
                series={[{ label: sel.s.id, points: sel.pts.filter((p) => p[0] >= cutoff) }]} />
            </div>
          ) : null}
        </div>
      )}
      <div className="wq-note">{tw('Source: FRED, Federal Reserve Bank of St. Louis')}</div>
    </Panel>
  )
}

// ================================================================================================ crypto
const STABLE = /USD|DAI|EUR|BUIDL|FDUSD|PYUSD|USDE|USDS|USDT|USDC|TUSD|GHO|RLUSD|FRAX|XAUT|PAXG/
const WRAPPED = /^(WBTC|WETH|STETH|WSTETH|WEETH|CBBTC|RETH|METH|EZETH|RSETH|BETH|WBETH|JITOSOL|MSOL|LBTC|SOLVBTC|CLBTC|BSC-USD|FIGR_HELOC)$/
const CRYPTO_INFO = 'FEAR & GREED: Alternative.me\'s crypto index from volatility, momentum and volume, social media, bitcoin\'s dominance and search trends; 0 extreme fear, 100 extreme greed, daily since 2018.\n'
  + 'MARKET: the value of every coin and bitcoin\'s and ether\'s shares (CoinGecko). CoinGecko gives no free history of the total: Deepwater records it once a day from the first use.\n'
  + 'ALTCOIN SEASON: of the 50 largest coins after bitcoin (stablecoins and wrapped or staked tokens left out), the share that did better than bitcoin over 90 days, from Binance\'s daily closes (coins Binance does not list are skipped). 75 or more: altcoin season; 25 or less: bitcoin season.'
export function CryptoWidget({ w, h }: WidgetProps) {
  const [view, setView] = useWidgetSetting('view', 0)
  const r = useRpc<CryptoSentiment>('cryptosentiment.get', {}, [], 15 * 60_000)
  const d = r.data
  const alts = useMemo(() => (d?.coins ?? []).filter((c) => c.symbol !== 'BTC' && !STABLE.test(c.symbol) && !WRAPPED.test(c.symbol) && !/wrapped|staked|bridged/i.test(c.name)).slice(0, 50), [d])
  const syms = useMemo(() => (view === 1 && alts.length ? ['BINANCE:BTCUSDT', ...alts.map((c) => `BINANCE:${c.symbol}USDT`)] : []), [view, alts])
  const { bars, loading } = useDaily(syms, 100)
  const season = useMemo(() => {
    const ret = (s: string) => { const b = bars[s]; if (!b || b.length < 85) return null; const a = b[Math.max(0, b.length - 91)].close, z = b[b.length - 1].close; return a > 0 ? (z / a - 1) * 100 : null }
    const btc = ret('BINANCE:BTCUSDT')
    if (!fin(btc)) return null
    const rows = alts.map((c) => ({ c, r: ret(`BINANCE:${c.symbol}USDT`) })).filter((x) => fin(x.r)) as { c: (typeof alts)[number]; r: number }[]
    if (rows.length < 10) return null
    const better = rows.filter((x) => x.r > btc).length
    return { btc, rows: rows.sort((a, b) => b.r - a.r), index: (better / rows.length) * 100, n: rows.length }
  }, [bars, alts])
  const p = pal()
  const fng = d?.fng ?? []
  const last = fng.at(-1)?.[1] ?? null
  const ago = (days: number) => { const t = (fng.at(-1)?.[0] ?? 0) - days * 86400; const x = [...fng].reverse().find((q) => q[0] <= t); return x?.[1] ?? null }
  const cls = (v: number | null) => (v == null ? '' : v < 25 ? 'Extreme fear' : v < 45 ? 'Fear' : v <= 55 ? 'Neutral' : v <= 75 ? 'Greed' : 'Extreme greed')
  const gs = Math.min(220, Math.max(140, w / 3))
  return (
    <Panel className="wq" title={tw('Crypto sentiment')} info={tw(CRYPTO_INFO)}
      right={<PillBar variant="boxed" px={10} items={[tw('FEAR & GREED'), tw('ALTCOIN SEASON')]} current={view} onChange={setView} />}>
      {!d ? <Msg>{r.error || tw('Loading…')}</Msg> : view === 0 ? (
        <div className="wq-scroll">
          <div className="wq-row" style={{ gap: 20, alignItems: 'flex-end' }}>
            <Gauge value={last} size={gs} label={tw(d.fngClass || cls(last))} />
            <div className="wq-kv wq-grow">
              <div><span>{tw('Yesterday')}</span><b>{ago(1) ?? '—'}</b></div>
              <div><span>{tw('A week ago')}</span><b>{ago(7) ?? '—'}</b></div>
              <div><span>{tw('A month ago')}</span><b>{ago(30) ?? '—'}</b></div>
              <div><span>{tw('A year ago')}</span><b>{ago(365) ?? '—'}</b></div>
              <div><span>{tw('Total market')}</span><b>{money(d.global.totalCap)}</b></div>
              <div><span>{tw('24h change')}</span><b className={signCls(d.global.change24hPct)}>{signedPct(d.global.change24hPct)}</b></div>
              <div><span>{tw('BTC dominance')}</span><b>{fixed(d.global.btcDominance, 1)}%</b></div>
              <div><span>{tw('ETH dominance')}</span><b>{fixed(d.global.ethDominance, 1)}%</b></div>
              <div><span>{tw('24h volume')}</span><b>{money(d.global.totalVolume)}</b></div>
            </div>
          </div>
          <div className="wq-sub" style={{ marginTop: 8 }}>{tw('Fear & Greed, one year')}</div>
          <LineChart height={Math.max(100, (h - gs - 120) / 2)} fmt={(v) => fixed(v, 0)} yMin={0} yMax={100}
            bands={[[0, 25, alpha(p.down, 28)], [75, 100, alpha(p.up, 28)]]}
            series={[{ label: 'F&G', points: fng.filter((x) => x[0] * 1000 >= Date.now() - 366 * 86400_000).map((x) => [x[0] * 1000, x[1]] as [number, number]) }]} />
          <div className="wq-sub" style={{ marginTop: 8 }}>{d.snapshots.length > 7 ? tw('Total market value (recorded)') : tw('Bitcoin market value, one year')}</div>
          <LineChart area height={Math.max(100, (h - gs - 120) / 2)} fmt={(v) => money(v, 1)}
            series={[d.snapshots.length > 7 ? { label: tw('Total'), points: d.snapshots.map((x) => [isoDay(x[0]), x[1]] as [number, number]) } : { label: 'BTC', points: d.btcCap }]} />
        </div>
      ) : !season ? <Msg>{loading ? tw('Reading %1 coins on Binance…', syms.length) : tw('Not enough coins on Binance')}</Msg> : (
        <div className="wq-scroll">
          <div className="wq-row" style={{ gap: 20, alignItems: 'flex-end' }}>
            <Gauge value={season.index} size={gs} label={season.index >= 75 ? tw('Altcoin season') : season.index <= 25 ? tw('Bitcoin season') : tw('Neutral')} />
            <div className="wq-kv wq-grow">
              <div><span>{tw('Coins compared')}</span><b>{season.n}</b></div>
              <div><span>{tw('BTC 90 days')}</span><b className={signCls(season.btc)}>{signedPct(season.btc, 1)}</b></div>
              <div><span>{tw('Beat bitcoin')}</span><b>{season.rows.filter((x) => x.r > season.btc).length}</b></div>
            </div>
          </div>
          <div className="wq-sub" style={{ marginTop: 8 }}>{tw('90-day return against bitcoin')}</div>
          <BarChart horizontal showValues colorBySign labels={season.rows.map((x) => x.c.symbol)} groups={[{ label: '', values: season.rows.map((x) => x.r - season.btc) }]}
            height={season.rows.length * 16} fmt={(v) => signedPct(v, 1)} />
        </div>
      )}
      <div className="wq-note">{tw('Data: Alternative.me, CoinGecko, Binance')}{d?.errors.length ? ` · ${d.errors.join(' · ')}` : ''}</div>
    </Panel>
  )
}
