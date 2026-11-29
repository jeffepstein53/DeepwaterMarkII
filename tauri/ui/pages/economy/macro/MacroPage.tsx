// Economy › Macro (the Qt app's economy::MacroPage): the globe of the 82 economies with the asset registry (G20,
// regions, ☆ WATCH), the cadence filters, and each economy's Asset File (AssetFile.tsx).
// Hooks: DW_MACRO_GROUP (0–6), DW_MACRO_COUNTRY (iso2), DW_MACRO_TAB (0–3), DW_MACRO_DETAIL (inflation|rate|gdp|unemployment|confidence).
import { useEffect, useMemo, useRef, useState } from 'react'
import '../economy.css'
import { t } from '../../../core/i18n'
import { hook, useEvent, useInterval, usePageActive, useRpc } from '../../../core/page'
import { get, set } from '../../../core/settings'
import { Tip } from '../../../kit'
import { economies, groups, macroSnapshot, macroStatus, toggleWatch, watchlist, macroEnsure, type Economy, type Group, type Ind } from '../../../api/macro'
import { Globe, type GlobeHandle } from './Globe'
import { AssetFile } from './AssetFile'

const GROUPS: Group[] = ['G20', 'America', 'Europe', 'Africa', 'Asia', 'Oceania', 'Watch']

function useBlink() {
  const [phase, setPhase] = useState(0)
  useInterval(() => setPhase((p) => p + 1), 500)
  return { on: phase % 2 === 0, phase }
}

export default function MacroPage() {
  const active = usePageActive()
  const blink = useBlink()
  const [rev, setRev] = useState(0)
  useEvent('macro', () => setRev((r) => r + 1))
  useEvent('centralbanks', () => setRev((r) => r + 1))
  useEffect(() => { if (active) macroEnsure().catch(() => {}) }, [active])
  const status = useRpc<Awaited<ReturnType<typeof macroStatus>>>('macro.status', { deep: false }, [rev], 30_000)
  const all = useRpc<Economy[]>('macro.economies', {}, [])
  const groupInfo = useRpc<Awaited<ReturnType<typeof groups>>>('macro.groups', null, [])
  const infl = useRpc<Awaited<ReturnType<typeof macroSnapshot>>>('macro.snapshot', { ind: 'Inflation' as Ind }, [rev])
  const [watch, setWatch] = useState<string[]>([])
  useEffect(() => { watchlist().then(setWatch).catch(() => {}) }, [])
  useEvent<string[]>('macro.watchlist', (w) => setWatch(w))
  const [group, setGroupState] = useState<Group>(() => GROUPS[Math.max(0, Math.min(6, Number(get('economy.macro.registryGroup', 0)) || 0))])
  const [list, setList] = useState<Economy[]>([])
  useEffect(() => { economies(group).then(setList).catch(() => setList([])) }, [group, watch.join(',')])
  const [filters, setFilters] = useState({ live: true, monthly: true, annual: true })
  const [file, setFile] = useState<string | null>(null)
  const [highlight, setHighlight] = useState<string[]>([])
  const [menu, setMenu] = useState<{ iso: string; x: number; y: number } | null>(null)
  const globe = useRef<GlobeHandle>(null)
  const byIso = useMemo(() => new Map((all.data ?? []).map((e) => [e.iso2, e])), [all.data])
  const inflFreq = useMemo(() => new Map((infl.data ?? []).map((r) => [r.iso2, r.latest.freq])), [infl.data])

  // hooks of the Qt page
  useEffect(() => {
    const g = hook('DW_MACRO_GROUP'); if (g != null) setGroupState(GROUPS[Math.max(0, Math.min(6, Number(g)))])
    const c = hook('DW_MACRO_COUNTRY'); if (c) setFile(c.toLowerCase())
  }, [])

  const shown = list.filter((e) => {
    if (e.hasPolicyRate) return filters.live
    if (inflFreq.get(e.iso2) === 'M') return filters.monthly
    return filters.annual
  })
  const choose = (g: Group) => { setGroupState(g); set('economy.macro.registryGroup', GROUPS.indexOf(g)) }
  const euroMembers = (iso: string) => iso === 'ez' ? ['ez', ...(all.data ?? []).filter((e) => e.euroMember).map((e) => e.iso2)] : [iso]
  const hoverRow = (iso: string) => {
    if (!iso) { setHighlight([]); return }
    const e = byIso.get(iso)
    if (!e) return
    setHighlight(euroMembers(iso))
    globe.current?.flyTo(e.lat, e.lon)
  }
  const tint = useMemo(() => {
    const out: Record<string, number> = {}
    if (group === 'Watch') for (const iso of watch) for (const m of euroMembers(iso)) out[m] = 90
    return out
  }, [group, watch.join(','), all.data])
  const cov = status.data?.coverage
  const compact = typeof window !== 'undefined' && window.innerWidth < 700

  return (
    <div className="eco-page eco-macro" onClick={() => menu && setMenu(null)}>
      <div className="eco-topbar">
        <svg className="eco-globe-icon" width="14" height="14" viewBox="-7 -7 14 14"><ellipse rx="5.5" ry="5.5" /><ellipse rx="2.3" ry="5.5" /><line x1="-5.5" x2="5.5" /></svg>
        <i className={`eco-dot ${blink.on ? 'on' : ''}`} />
        {!compact && <span className="eco-surv">{t('economy', 'GLOBAL ASSET NETWORK — LIVE SURVEILLANCE')}{blink.phase % 3 !== 2 && <b className="eco-caret" />}</span>}
        <Tip text={t('economy', 'Economies in the registry · economies with monthly official series · economies with a daily policy-rate feed (central bank or BIS; the euro area counts once)')}>
          <span className="eco-coverage">{t('economy', '• %1 ECONOMIES · %2 MONTHLY · %3 LIVE FEEDS', cov?.economies ?? 82, cov?.monthly ?? 0, cov?.liveFeeds ?? 0)}</span>
        </Tip>
      </div>
      <div className="eco-stack">
        <div className="eco-globeview" hidden={!!file}>
          <div className="eco-globe-area">
            <Globe ref={globe} highlight={highlight} tint={tint} nameOf={(iso) => byIso.get(iso)?.displayName ?? null}
              onHover={() => {}} onClick={(iso) => { const e = byIso.get(iso); if (e) setFile(e.iso2) }}
              onContext={(iso, x, y) => { if (byIso.get(iso)) setMenu({ iso, x, y }) }} />
            <div className="eco-controls">
              <button className="eco-reset" title="" onClick={() => globe.current?.resetView()}><svg width="12" height="12" viewBox="-6 -6 12 12"><path d="M3.8 -4.6 A5 5 0 1 0 4.3 -1.6" /><path d="M3.8 -4.6 L4.3 -1.6" /></svg></button>
              <div className="eco-segs">
                {(['live', 'monthly', 'annual'] as const).map((k, i) => (
                  <button key={k} className={`eco-seg s${i} ${filters[k] ? 'on' : ''}`} onClick={() => setFilters({ ...filters, [k]: !filters[k] })}>
                    {[t('economy', '• LIVE FEED'), t('economy', '• MONTHLY'), t('economy', '• ANNUAL')][i]}
                  </button>
                ))}
              </div>
            </div>
          </div>
          <div className="eco-registry">
            <div className="eco-reg-head">
              <i className={`eco-dot small ${blink.on ? 'on' : ''}`} />
              <span className="eco-reg-title">{t('economy', 'ASSET REGISTRY')}{blink.phase % 3 !== 2 && <b className="eco-caret" />}</span>
              <span className="eco-reg-count">{shown.length}</span>
            </div>
            <div className="eco-reg-tabs">
              {GROUPS.map((g) => (
                <button key={g} className={`eco-reg-tab ${g === group ? 'on' : ''}`} onClick={() => choose(g)}>
                  {groupInfo.data?.find((x) => x.group === g)?.label ?? g}
                </button>
              ))}
            </div>
            <div className="eco-reg-rows" onMouseLeave={() => hoverRow('')}>
              {shown.map((e, i) => {
                const listed = watch.includes(e.iso2)
                return (
                  <div key={e.iso2} className={`eco-reg-row ${e.hasPolicyRate ? 'live' : ''}`} onMouseEnter={() => hoverRow(e.iso2)} onClick={() => setFile(e.iso2)}>
                    <span className="n">{String(i + 1).padStart(2, '0')}</span>
                    <img src={e.flag} width={21} height={14} alt="" />
                    <span className="name">{e.displayName.toUpperCase()}</span>
                    <Tip text={listed ? t('economy', 'Remove from the watchlist') : t('economy', 'Add to the watchlist')}>
                      <span className={`star ${listed ? 'on' : ''}`} onClick={(ev) => { ev.stopPropagation(); toggleWatch(e.iso2).then(setWatch) }}>{listed ? '★' : '☆'}</span>
                    </Tip>
                    <span className={`badge ${e.badge === 'WB' ? 'dim' : ''}`}><i />{e.badge}</span>
                  </div>
                )
              })}
              {!shown.length && group === 'Watch' && (
                <div className="eco-reg-empty">{t('economy', 'Your watchlist is empty. Add a country with the ☆ of its row in the other tabs, or with a right-click on the globe.')}</div>
              )}
            </div>
          </div>
        </div>
        {file && <AssetFile iso={file} onClose={() => { setFile(null); setHighlight([]) }} onOpen={(iso) => setFile(iso)} rev={rev} />}
      </div>
      {menu && (
        <div className="eco-menu" style={{ left: menu.x, top: menu.y }}>
          <button onClick={() => { toggleWatch(menu.iso).then(setWatch); setMenu(null) }}>
            {watch.includes(menu.iso) ? t('economy', 'Remove %1 from the watchlist', byIso.get(menu.iso)?.displayName) : t('economy', 'Add %1 to the watchlist', byIso.get(menu.iso)?.displayName)}
          </button>
          <button onClick={() => { setFile(menu.iso); setMenu(null) }}>{t('economy', 'Open %1', byIso.get(menu.iso)?.displayName)}</button>
        </div>
      )}
    </div>
  )
}
