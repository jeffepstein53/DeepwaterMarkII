// Geo › Geo: the globe of raw materials. Left, the sidebar: COMMODITIES (each with its live price; a row turns its
// production sites on or off; a category's header turns all of its sites on or off, its ▾ folds its rows) and SHIPPING (container and tanker lanes, chokepoints, live AIS ships); the DETAIL of what
// was clicked, in a card over the globe. Centre, the globe (GeoGlobe.tsx). Phones (width < 760): the globe on top, the sidebar under it.
// Settings: geo.geo.commodities, geo.geo.folded (categories whose rows are folded), geo.geo.lanes, geo.geo.chokepoints, geo.geo.ais, geo.geo.shipKinds, geo.geo.minLength.
import { useEffect, useMemo, useRef, useState } from 'react'
import './geo.css'
import { t } from '../../../core/i18n'
import { locale } from '../../../core/i18n'
import { openWebLink } from '../../../core/ipc'
import { usePageActive, useRpc } from '../../../core/page'
import { useQuotes, instruments, type Instrument, type Quote } from '../../../core/quotes'
import { useSetting } from '../../../core/settings'
import { num, pct } from '../../../core/format'
import { signColor } from '../../../core/theme'
import { Flag, Panel } from '../../../kit'
import { shellHooks } from '../../../shell/hooks'
import type { ShipKind, Ships } from '../../../api/geo'
import { ALL_SYMBOLS, COMMODITIES, GROUPS, chokepoints, commodityByKey, countries, groupColour, laneColour, lanes, shipColour, sites,
  type Chokepoint, type Country, type Lane, type Site } from './data'
import { GeoGlobe, selKey, type GlobeHandle, type Sel } from './GeoGlobe'

const LENGTHS = [0, 200, 300]
/** A price with its instrument's decimals (the catalogue's, as Markets Watch shows it). */
const fmt = (q: Quote | undefined, inst: Instrument | undefined) => (q?.price != null ? num(q.price, inst?.decimals ?? 2) : '—')
function age(s: number): string {
  if (s < 60) return t('geo', '%1 s ago', s)
  if (s < 3600) return t('geo', '%1 min ago', Math.floor(s / 60))
  return t('geo', '%1 h ago', Math.floor(s / 3600))
}
let regionNames: Intl.DisplayNames | null = null
function countryName(iso2: string): string {
  try { regionNames ??= new Intl.DisplayNames([locale()], { type: 'region' }); return regionNames.of(iso2.toUpperCase()) ?? iso2 } catch { return iso2 }
}

export default function GeoPage() {
  const active = usePageActive()
  const [land, setLand] = useState<Country[]>([])
  const [allSites, setSites] = useState<Site[]>([])
  const [allChokes, setChokes] = useState<Chokepoint[]>([])
  const [allLanes, setLanes] = useState<Lane[]>([])
  const [loadError, setLoadError] = useState('')
  useEffect(() => {
    const fail = (file: string) => (e: unknown) => {
      console.error(`[geo] ${file}`, e)
      setLoadError((m) => (m ? m + '\n' : '') + t('geo', 'Could not read %1.', file))
    }
    countries().then(setLand).catch(fail('macro/countries.json'))
    sites().then(setSites).catch(fail('geo/sites.json'))
    chokepoints().then(setChokes).catch(fail('geo/chokepoints.json'))
    lanes().then(setLanes).catch(fail('geo/routes.json'))
  }, [])
  const [names, setNames] = useState<Map<string, Instrument>>(new Map())
  useEffect(() => { instruments().then((l) => setNames(new Map(l.map((i) => [i.symbol, i])))).catch(() => {}) }, [])

  const [onKeys, setOnKeys] = useSetting<string[]>('geo.geo.commodities', COMMODITIES.map((c) => c.key))
  const [folded, setFolded] = useSetting<string[]>('geo.geo.folded', [])
  const [laneKinds, setLaneKinds] = useSetting<string[]>('geo.geo.lanes', ['container', 'tanker'])
  const [showChokes, setShowChokes] = useSetting<boolean>('geo.geo.chokepoints', true)
  const [ais, setAis] = useSetting<boolean>('geo.geo.ais', true)
  const [shipKinds, setShipKinds] = useSetting<ShipKind[]>('geo.geo.shipKinds', ['cargo', 'tanker'])
  const [minLength, setMinLength] = useSetting<number>('geo.geo.minLength', 200)
  const [selected, setSelected] = useState<Sel | null>(null)
  const globe = useRef<GlobeHandle>(null)

  const quotes = useQuotes(ALL_SYMBOLS)
  const live = useRpc<Ships>(ais && active ? 'geo.ships' : null, { kinds: shipKinds, minLength }, [ais, active, shipKinds.join(','), minLength], 10_000)
  const ships = ais && shipKinds.length ? (live.data?.ships ?? []) : []

  const on = useMemo(() => new Set(onKeys), [onKeys.join(',')])
  const shownSites = useMemo(() => allSites.filter((s) => on.has(s.commodity)), [allSites, on])
  const shownLanes = useMemo(() => allLanes.filter((l) => laneKinds.includes(l.kind)), [allLanes, laneKinds.join(',')])
  const shownChokes = showChokes ? allChokes : []
  const siteCount = useMemo(() => { const m = new Map<string, number>(); for (const s of allSites) m.set(s.commodity, (m.get(s.commodity) ?? 0) + 1); return m }, [allSites])
  // a selected ship follows its new position (or goes when it is no longer drawn)
  useEffect(() => {
    if (selected?.type !== 'ship') return
    const s = ships.find((x) => x.mmsi === selected.ship.mmsi)
    if (s !== selected.ship) setSelected(s ? { type: 'ship', ship: s } : null)
  }, [live.data])

  const toggle = <T,>(list: T[], v: T) => (list.includes(v) ? list.filter((x) => x !== v) : [...list, v])
  const select = (s: Sel | null, fly = false) => {
    setSelected(s)
    if (s && fly) {
      const p = s.type === 'site' ? s.site : s.type === 'choke' ? s.choke : s.ship
      globe.current?.flyTo(p.lon, p.lat)
    }
  }

  return (
    <div className="geo">
      <aside className="geo-side">
        <Panel title={t('geo', 'COMMODITIES')} info={t('geo', "Where the raw materials come from: the largest producing sites of each commodity, with its live price (Yahoo Finance futures, as in Markets Watch). Click a row to show or hide its sites, a category's name to show or hide all of its sites, ▾ to fold its rows.")}
          right={<>
            <button className="geo-mini" onClick={() => setOnKeys(COMMODITIES.map((c) => c.key))}>{t('geo', 'ALL')}</button>
            <button className="geo-mini" onClick={() => setOnKeys([])}>{t('geo', 'NONE')}</button>
          </>}>
          <div className="geo-list">
            {GROUPS.map((g) => {
              const members = COMMODITIES.filter((c) => c.group === g.id)
              const nOn = members.filter((c) => on.has(c.key)).length
              const isFolded = folded.includes(g.id)
              const keys = members.map((c) => c.key)
              return (
              <div key={g.id}>
                <div className="geo-group">
                  <button className={`geo-group-toggle${nOn ? ' on' : ''}`} onClick={() => setOnKeys(nOn ? onKeys.filter((k) => !keys.includes(k)) : [...onKeys.filter((k) => !keys.includes(k)), ...keys])}
                    title={nOn ? t('geo', 'Hide the sites of this category') : t('geo', 'Show the sites of this category')}>
                    <i className={`geo-check${nOn === members.length ? ' on' : nOn ? ' part' : ''}`} />
                    <span className="dw-micro">{t('geo', g.label)}</span>
                    {nOn && nOn < members.length ? <span className="geo-n">{nOn}/{members.length}</span> : null}
                  </button>
                  <button className="geo-fold" onClick={() => setFolded(toggle(folded, g.id))} aria-expanded={!isFolded}
                    title={isFolded ? t('geo', 'Show the rows of this category') : t('geo', 'Fold the rows of this category')}><i className={`geo-chev${isFolded ? ' folded' : ''}`} /></button>
                </div>
                {isFolded ? null : members.map((c) => {
                  const q = quotes.get(c.symbols[0])
                  const isOn = on.has(c.key)
                  return (
                    <button key={c.key} className={`geo-row${isOn ? ' on' : ''}`} onClick={() => setOnKeys(toggle(onKeys, c.key))}
                      title={c.symbols.map((s) => names.get(s)?.name ?? s).join(' · ')}>
                      <i className="geo-dot" style={{ background: isOn ? groupColour(c.group) : 'transparent', borderColor: groupColour(c.group) }} />
                      <span className="geo-name">{t('geo', c.label)}<span className="geo-n">{siteCount.get(c.key) ?? 0}</span></span>
                      <span className="geo-px">{fmt(q, names.get(c.symbols[0]))}</span>
                      <span className="geo-ch" style={{ color: q?.changePct != null ? signColor(q.changePct) : undefined }}>{q ? pct(q.changePct) : ''}</span>
                    </button>
                  )
                })}
              </div>
              )
            })}
          </div>
        </Panel>

        <Panel title={t('geo', 'SHIPPING')} info={t('geo', 'The main sea lanes of container ships and tankers (drawn by Deepwater from their usual waypoints, not a count of ships), the chokepoints they go through, and the live positions of large cargo ships and tankers from AISStream.io.')}>
          <div className="geo-list">
            <Toggle on={laneKinds.includes('container')} colour={laneColour('container')} line onClick={() => setLaneKinds(toggle(laneKinds, 'container'))}>{t('geo', 'Container lanes')}</Toggle>
            <Toggle on={laneKinds.includes('tanker')} colour={laneColour('tanker')} line onClick={() => setLaneKinds(toggle(laneKinds, 'tanker'))}>{t('geo', 'Tanker lanes')}</Toggle>
            <Toggle on={showChokes} diamond onClick={() => setShowChokes(!showChokes)}>{t('geo', 'Chokepoints')}</Toggle>
            {showChokes ? (
              <div className="geo-chokes">
                {allChokes.map((c) => (
                  <button key={c.id} className={selKey(selected) === `choke:${c.id}` ? 'on' : ''} onClick={() => select({ type: 'choke', choke: c }, true)}>{c.name}</button>
                ))}
              </div>
            ) : null}
            <Toggle on={ais} onClick={() => setAis(!ais)}>{t('geo', 'Live ships (AIS)')}</Toggle>
            {ais ? <AisBlock data={live.data} error={live.error} kinds={shipKinds} setKinds={setShipKinds} minLength={minLength} setMinLength={setMinLength} /> : null}
          </div>
        </Panel>

      </aside>
      <main className="geo-main">
        <GeoGlobe ref={globe} countries={land} lanes={shownLanes} chokes={shownChokes} sites={shownSites} ships={ships}
          selected={selected} onSelect={(s) => select(s)} />
        {selected ? (
          <Panel title={t('geo', 'DETAIL')} className="geo-card" right={<button className="geo-mini" onClick={() => setSelected(null)} title={t('geo', 'Close')}>✕</button>}>
            <Detail sel={selected} quotes={quotes} names={names} lanes={allLanes} />
          </Panel>
        ) : null}
        {loadError ? <div className="dw-status error">{loadError}</div> : null}
      </main>
    </div>
  )
}

function Toggle(props: { on: boolean; colour?: string; line?: boolean; diamond?: boolean; onClick: () => void; children: React.ReactNode }) {
  const { on, colour, line, diamond } = props
  return (
    <button className={`geo-row geo-toggle${on ? ' on' : ''}`} onClick={props.onClick}>
      <i className={`geo-check${on ? ' on' : ''}`} />
      {line ? <i className="geo-swatch-line" style={{ borderColor: colour }} /> : diamond ? <i className="geo-swatch-diamond" /> : null}
      <span className="geo-name">{props.children}</span>
    </button>
  )
}

function AisBlock(props: { data: Ships | undefined; error: string | null; kinds: ShipKind[]; setKinds: (k: ShipKind[]) => void; minLength: number; setMinLength: (n: number) => void }) {
  const { data, kinds, setKinds, minLength, setMinLength } = props
  const flip = (k: ShipKind) => setKinds(kinds.includes(k) ? kinds.filter((x) => x !== k) : [...kinds, k])
  let status: React.ReactNode = null
  const feed = data?.feed
  if (props.error) status = <span className="geo-err">{props.error}</span>
  else if (!data || feed === 'idle' || feed === 'connecting') status = <span>{t('geo', 'Connecting to AISStream…')}</span>
  else if (feed === 'nokey') status = (
    <span>{t('geo', 'Live ships need a free AISStream.io key (sign in there with GitHub), entered in Sources.')}{' '}
      <button className="geo-link" onClick={() => openWebLink('https://aisstream.io/apikeys')}>aisstream.io</button>{' · '}
      <button className="geo-link" onClick={() => shellHooks.navigate('sources/sources')}>{t('geo', 'Open Sources')}</button></span>)
  else if (feed === 'disabled') status = <span>{t('geo', 'AISStream is switched off in Sources.')}</span>
  else if (feed === 'error') status = <span className="geo-err">{t('geo', 'AISStream: %1. Trying again.', data.error)}</span>
  return (
    <div className="geo-ais">
      <div className="geo-pills">
        <button className={kinds.includes('cargo') ? 'on' : ''} onClick={() => flip('cargo')}><i style={{ background: shipColour('cargo') }} />{t('geo', 'CARGO')}{data ? <em>{data.cargo}</em> : null}</button>
        <button className={kinds.includes('tanker') ? 'on' : ''} onClick={() => flip('tanker')}><i style={{ background: shipColour('tanker') }} />{t('geo', 'TANKERS')}{data ? <em>{data.tankers}</em> : null}</button>
      </div>
      <div className="geo-pills">
        {LENGTHS.map((n) => (
          <button key={n} className={minLength === n ? 'on' : ''} onClick={() => setMinLength(n)}>{n ? t('geo', '≥ %1 M', n) : t('geo', 'ANY LENGTH')}</button>
        ))}
      </div>
      {status ? <div className="geo-status">{status}</div> : null}
      {data && (feed === 'open' || data.tracked > 0) ? (
        <div className="geo-status">
          {feed === 'open' ? <span className="dw-live on"><i />{t('geo', 'LIVE')}</span> : null}{' '}
          {t('geo', '%1 shown · %2 ships heard, %3 with their type known', data.ships.length, data.tracked, data.classified)}
        </div>
      ) : null}
      <div className="geo-foot">{t('geo', 'AIS types 70–79 (cargo: container ships and bulk carriers alike) and 80–89 (tankers). Coastal receivers only: a ship out at sea keeps its last position.')}</div>
    </div>
  )
}

function Detail({ sel, quotes, names, lanes }: { sel: Sel; quotes: Map<string, Quote>; names: Map<string, Instrument>; lanes: Lane[] }) {
  if (sel.type === 'site') {
    const s = sel.site
    const c = commodityByKey.get(s.commodity)!
    return (
      <div className="geo-detail">
        <div className="geo-title">{s.name}</div>
        <div className="geo-sub"><Flag code={s.country} w={16} h={11} /> {countryName(s.country)} · {t('geo', s.kind)}</div>
        <div className="geo-kv"><i className="geo-dot" style={{ background: groupColour(c.group), borderColor: groupColour(c.group) }} />{t('geo', c.label)}</div>
        {c.symbols.map((sym) => {
          const q = quotes.get(sym)
          return (
            <div className="geo-quote" key={sym}>
              <span>{names.get(sym)?.name ?? sym}</span>
              <span className="geo-px">{fmt(q, names.get(sym))}</span>
              <span className="geo-ch" style={{ color: q?.changePct != null ? signColor(q.changePct) : undefined }}>{q ? pct(q.changePct) : ''}</span>
            </div>
          )
        })}
        {s.note ? <p>{s.note}</p> : null}
        {s.source ? <button className="geo-link" onClick={() => openWebLink(s.source!)}>{t('geo', 'Source')} ↗</button> : null}
      </div>
    )
  }
  if (sel.type === 'choke') {
    const c = sel.choke
    const via = lanes.filter((l) => l.via.includes(c.id))
    return (
      <div className="geo-detail">
        <div className="geo-title">{c.name}</div>
        {c.oil ? <div className="geo-fact"><span className="dw-micro">{t('geo', 'OIL')}</span>{c.oil}</div> : null}
        {c.traffic ? <div className="geo-fact"><span className="dw-micro">{t('geo', 'TRAFFIC')}</span>{c.traffic}</div> : null}
        {c.note ? <p>{c.note}</p> : null}
        {via.length ? (
          <div className="geo-fact"><span className="dw-micro">{t('geo', 'LANES DRAWN THROUGH IT')}</span>
            {via.map((l) => <div key={l.id} className="geo-kv"><i className="geo-swatch-line" style={{ borderColor: laneColour(l.kind) }} />{l.name}</div>)}
          </div>
        ) : null}
        <div className="geo-links">
          {c.source ? <button className="geo-link" onClick={() => openWebLink(c.source!)}>{t('geo', 'Source')} ↗</button> : null}
          {c.traffic_source ? <button className="geo-link" onClick={() => openWebLink(c.traffic_source!)}>{t('geo', 'Traffic source')} ↗</button> : null}
        </div>
      </div>
    )
  }
  const s = sel.ship
  const row = (k: string, v: React.ReactNode) => <div className="geo-quote"><span>{k}</span><span className="geo-px">{v}</span></div>
  return (
    <div className="geo-detail">
      <div className="geo-title">{s.name || `MMSI ${s.mmsi}`}</div>
      <div className="geo-kv"><i className="geo-dot" style={{ background: shipColour(s.kind), borderColor: shipColour(s.kind) }} />{s.kind === 'cargo' ? t('geo', 'Cargo ship') : t('geo', 'Tanker')}</div>
      {row(t('geo', 'Length'), s.length != null ? `${s.length} m` : '—')}
      {row(t('geo', 'Speed'), s.sog != null ? `${s.sog.toFixed(1)} kn` : '—')}
      {row(t('geo', 'Course'), s.cog != null ? `${Math.round(s.cog)}°` : '—')}
      {row(t('geo', 'Destination'), s.destination || '—')}
      {row(t('geo', 'Position'), `${Math.abs(s.lat).toFixed(2)}°${s.lat >= 0 ? 'N' : 'S'} ${Math.abs(s.lon).toFixed(2)}°${s.lon >= 0 ? 'E' : 'W'}`)}
      {row(t('geo', 'Last report'), age(s.ageS))}
      {row('MMSI', String(s.mmsi))}
      <div className="geo-foot">{t('geo', 'AIS data from AISStream.io, as broadcast by the ship.')}</div>
    </div>
  )
}
