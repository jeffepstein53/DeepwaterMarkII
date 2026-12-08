// Geo › Geo: the globe of raw materials. Left, the sidebar: COMMODITIES (each with its live price; a row turns its
// production sites on or off; a category's header turns all of its sites on or off, its ▾ folds its rows), CROP HEALTH (the growing regions'
// weekly satellite vegetation health, CropHealth.tsx) and SHIPPING (container and tanker lanes, chokepoints); the DETAIL of what was clicked, in a card over the globe. Centre, the globe (GeoGlobe.tsx). Phones (width < 760): the globe on top, the sidebar under it.
// Settings: geo.geo.commodities, geo.geo.folded (categories whose rows are folded), geo.geo.lanes, geo.geo.chokepoints, geo.geo.cropRings (crop sites ringed in their health's colour).
// No live ship positions: the history of sea traffic is Geo › History.
import { useEffect, useMemo, useRef, useState } from 'react'
import './geo.css'
import { t } from '../../../core/i18n'
import { locale } from '../../../core/i18n'
import { openWebLink } from '../../../core/ipc'
import { useQuotes, instruments, type Instrument, type Quote } from '../../../core/quotes'
import { useSetting } from '../../../core/settings'
import { usePageActive, useRpc } from '../../../core/page'
import type { CropHealth, Crops } from '../../../api/geo'
import { num, pct } from '../../../core/format'
import { signColor } from '../../../core/theme'
import { Flag, Panel } from '../../../kit'
import { ALL_SYMBOLS, COMMODITIES, GROUPS, chokepoints, commodityByKey, countries, groupColour, laneColour, lanes, sites,
  type Chokepoint, type Country, type Lane, type Site } from './data'
import { GeoGlobe, selKey, type GlobeHandle, type Sel } from './GeoGlobe'
import { CropBlock, CropList, healthColour } from './CropHealth'

/** A price with its instrument's decimals (the catalogue's, as Markets Watch shows it). */
const fmt = (q: Quote | undefined, inst: Instrument | undefined) => (q?.price != null ? num(q.price, inst?.decimals ?? 2) : '—')
let regionNames: Intl.DisplayNames | null = null
function countryName(iso2: string): string {
  try { regionNames ??= new Intl.DisplayNames([locale()], { type: 'region' }); return regionNames.of(iso2.toUpperCase()) ?? iso2 } catch { return iso2 }
}

export default function GeoPage() {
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
  const [cropRings, setCropRings] = useSetting<boolean>('geo.geo.cropRings', true)
  const [selected, setSelected] = useState<Sel | null>(null)
  const globe = useRef<GlobeHandle>(null)

  const quotes = useQuotes(ALL_SYMBOLS)
  // crop health: every growing region at once (NOAA publishes weekly; the backend reads it at most every 12 hours)
  const active = usePageActive()
  const regions = useMemo(() => [...new Set(allSites.flatMap((s) => (s.vhp ? [s.vhp] : [])))].sort(), [allSites])
  const crops = useRpc<Crops>(active && regions.length ? 'geo.crops' : null, { regions }, [active, regions.join(',')], 3 * 3600_000)
  const health = useMemo(() => new Map<string, CropHealth>((crops.data?.regions ?? []).map((r) => [r.key, r])), [crops.data])

  const on = useMemo(() => new Set(onKeys), [onKeys.join(',')])
  const shownSites = useMemo(() => allSites.filter((s) => on.has(s.commodity)), [allSites, on])
  const shownLanes = useMemo(() => allLanes.filter((l) => laneKinds.includes(l.kind)), [allLanes, laneKinds.join(',')])
  const shownChokes = showChokes ? allChokes : []
  const rings = useMemo(() => {
    const m = new Map<string, string>()
    if (cropRings) for (const s of shownSites) { const h = s.vhp ? health.get(s.vhp) : undefined; if (h?.year) m.set(s.id, healthColour(h.vhi)) }
    return m
  }, [cropRings, shownSites, health])
  const siteCount = useMemo(() => { const m = new Map<string, number>(); for (const s of allSites) m.set(s.commodity, (m.get(s.commodity) ?? 0) + 1); return m }, [allSites])

  const toggle = <T,>(list: T[], v: T) => (list.includes(v) ? list.filter((x) => x !== v) : [...list, v])
  const select = (s: Sel | null, fly = false) => {
    setSelected(s)
    if (s && fly) {
      const p = s.type === 'site' ? s.site : s.type === 'choke' ? s.choke : s.point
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

        <Panel title={t('geo', 'CROP HEALTH')} info={t('geo', "How the crops of the main growing regions are doing, seen from space: NOAA's weekly Vegetation Health Index (VHI, 0 to 100) of each region's land under that crop, from greenness and heat. Under 40 the crops are stressed (drought, heat), over 60 in good health. Δ NORMAL: against the mean of the same week since 1982. It runs ahead of the official crop reports, and matters in the growing season. Regions of the commodities shown, the most stressed first.")}>
          <Toggle on={cropRings} ring onClick={() => setCropRings(!cropRings)}>{t('geo', 'Ring the regions on the globe')}</Toggle>
          <CropList sites={shownSites} health={health} selectedId={selected?.type === 'site' ? selected.site.id : ''} onPick={(s) => select({ type: 'site', site: s }, true)} />
          {crops.loading && !crops.data ? <div className="geo-foot geo-crop-note">{t('geo', 'Reading NOAA STAR (the first time, every year since 1982)…')}</div> : null}
          {crops.error ? <div className="dw-status error">{crops.error}</div> : crops.data?.error ? <div className="geo-foot geo-crop-note">{t('geo', 'Not refreshed: %1', crops.data.error)}</div> : null}
          <div className="geo-foot geo-crop-note">{t('geo', 'Source: NOAA STAR Vegetation Health Products, a week about 6 days after it ends.')}</div>
        </Panel>

        <Panel title={t('geo', 'SHIPPING')} info={t('geo', 'The main sea lanes of container ships and tankers (drawn by Deepwater from their usual waypoints, not a count of ships), and the chokepoints they go through. How many ships went through them, day by day since 2019, is in Geo › History.')}>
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
          </div>
        </Panel>

      </aside>
      <main className="geo-main">
        <GeoGlobe ref={globe} countries={land} lanes={shownLanes} chokes={shownChokes} sites={shownSites} rings={rings}
          selected={selected} onSelect={(s) => select(s)} />
        {selected ? (
          <Panel title={t('geo', 'DETAIL')} className="geo-card" right={<button className="geo-mini" onClick={() => setSelected(null)} title={t('geo', 'Close')}>✕</button>}>
            <Detail sel={selected} quotes={quotes} names={names} lanes={allLanes} health={health} />
          </Panel>
        ) : null}
        {loadError ? <div className="dw-status error">{loadError}</div> : null}
      </main>
    </div>
  )
}

function Toggle(props: { on: boolean; colour?: string; line?: boolean; diamond?: boolean; ring?: boolean; onClick: () => void; children: React.ReactNode }) {
  const { on, colour, line, diamond, ring } = props
  return (
    <button className={`geo-row geo-toggle${on ? ' on' : ''}`} onClick={props.onClick}>
      <i className={`geo-check${on ? ' on' : ''}`} />
      {line ? <i className="geo-swatch-line" style={{ borderColor: colour }} /> : diamond ? <i className="geo-swatch-diamond" /> : ring ? <i className="geo-swatch-ring" /> : null}
      <span className="geo-name">{props.children}</span>
    </button>
  )
}

function Detail({ sel, quotes, names, lanes, health }: { sel: Sel; quotes: Map<string, Quote>; names: Map<string, Instrument>; lanes: Lane[]; health: Map<string, CropHealth> }) {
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
        {s.vhp && health.get(s.vhp) ? <CropBlock h={health.get(s.vhp)!} /> : null}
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
  return null
}
