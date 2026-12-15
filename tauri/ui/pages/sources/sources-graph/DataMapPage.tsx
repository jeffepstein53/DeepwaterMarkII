// Sources › Sources graph (the Qt app's DataMapPage): where Deepwater's data comes from and which tabs use it. Left:
// every declared source (live status dot), grouped by the main tab it feeds first, plus the local inputs that are not
// network sources; right: the main tabs and their sub-tabs in navigation order. A curve joins a source to each sub-tab
// it feeds. Hover a source, a sub-tab or a tab to light its links; the search lights the matching sources (French words
// also match their English forms) and Enter goes to the next match. Built from the registry's `pages` lists only.
// Test hooks: DW_DATAMAP_HOVER=<source id | tab/sub | tab>, DW_DATAMAP_SEARCH=<text>, DW_DATAMAP_DUMP=<file> (links as text).
import { useEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { t, tn } from '../../../core/i18n'
import { pal, isDark, useThemeRevision, FONT } from '../../../core/theme'
import { hook, useEvent, useRpc } from '../../../core/page'
import { call } from '../../../core/ipc'
import { useCanvas } from '../../../core/canvas'
import { touchEnabled } from '../../../core/touch'
import { TipBox } from '../../../kit'
import { TABS } from '../../../shell/nav'
import type { Access, SourceRow } from '../../../api/sources'
import { fold, shown } from '../common'
import { useSize } from '../../account/ui'
import '../sources.css'

type St = 'waiting' | 'active' | 'failing' | 'disabled' | 'local'
interface Src { id: string; name: string; publisher: string; data: string; terms: string; access: Access; pages: string[]; group: string; local: boolean; feeds: string[]; y: number }
interface Sub { page: string; tab: string; label: string }

const LOCALS = [
  { id: 'local-broker', name: 'Your broker\'s exports (MT4, MT5, cTrader)', data: 'Trade history files and the live bridge files the platforms write on this computer', pages: ['account/track-record', 'account/risk-calculator'] },
  { id: 'local-models', name: 'Downloaded AI models (files on this computer)', data: 'GGUF model files run by the environments, offline', pages: ['ai/agents'] },
  { id: 'local-clock', name: 'This computer\'s clock (computed by Deepwater)', data: 'Session hours and countdowns are computed from the time zones, no outside data', pages: ['global/market-hours'] },
]
/** Feeds of one institution declared separately, shown as one node. */
const NODE: Record<string, string> = { 'fed-press': 'federalreserve', 'ecb-press': 'ecb', 'boe-news': 'boe', 'boj-stat': 'boj', 'estat-dashboard': 'estat', 'sec-13f': 'sec-edgar', 'boc-valet': 'boc', 'yahoo-rss': 'yahoo' }
/** Sources declared under one id by two services: dw-core merges their pages in the crates' registration order (news
 *  before economy and charts), where the Qt app merged them in its link order, which made the data feed's declaration
 *  the first one. Its home page (the column of the node) is therefore that declaration's first page, as the Qt graph
 *  shows it (checked with DW_DATAMAP_DUMP on both apps). */
const HOME: Record<string, string> = { oecd: 'economy/macro', forexfactory: 'charts/charts', 'nasdaq-rss': 'charts/charts', yahoo: 'charts/charts' }
const FR_FORMS: Record<string, string[]> = {
  banque: ['bank'], banques: ['bank'], centrale: ['central'], centrales: ['central'], federale: ['federal'], europeenne: ['european'], europe: ['europ'],
  japon: ['japan'], angleterre: ['england'], suisse: ['swiss'], canada: ['canada'], australie: ['australia'], 'etats-unis': ['u.s.', 'us ', 'united states'],
  americain: ['u.s.', 'us '], statistiques: ['statistic'], statistique: ['statistic'], tresor: ['treasury'], bourse: ['exchange'], marche: ['market'],
  marches: ['market'], actualites: ['news', 'rss'], nouvelles: ['news'], calendrier: ['calendar'], mondiale: ['world'], reglements: ['settlements'],
  internationaux: ['international'], ministere: ['ministry'], finances: ['finance'], travail: ['labor'], emploi: ['employment', 'labor'], devises: ['currenc', 'fx'],
  taux: ['rate'], prix: ['price'], cours: ['price', 'quote'], petrole: ['oil', 'crude'], or: ['gold'], modeles: ['model'], courtier: ['broker'], horloge: ['clock'],
  recherche: ['research'], prevision: ['forecast'], previsions: ['forecast'], positions: ['position'], futures: ['futures'], obligations: ['bond'],
  chomage: ['unemployment'], croissance: ['growth', 'gdp'], pib: ['gdp'], video: ['youtube', 'stream'], direct: ['live'],
}
const HUES: Record<string, [string, string]> = {
  global: ['#e8b923', '#a16207'], news: ['#22d3ee', '#0e7490'], economy: ['#fb923c', '#c2410c'], positioning: ['#f87171', '#be123c'],
  market: ['#4ade80', '#15803d'], account: ['#94a3b8', '#475569'], ai: ['#a78bfa', '#6d28d9'],
}
/** One distinct hue per main tab, whatever the theme (a light and a dark variant). */
const tabColour = (tab: string) => (HUES[tab] ? HUES[tab][isDark() ? 0 : 1] : pal().textDim)
const statusText = (s: St) => s === 'active' ? t('sources', 'ACTIVE') : s === 'failing' ? t('sources', 'FAILING') : s === 'disabled' ? t('sources', 'DISABLED') : s === 'local' ? t('sources', 'LOCAL') : t('sources', 'WAITING')
const statusColour = (s: St) => { const c = pal(); return s === 'active' ? c.up : s === 'failing' ? c.down : s === 'disabled' ? c.textMute : s === 'local' ? c.accentText : c.textDim }
const accessText = (a: Access) => a === 'key' ? t('sources', 'API key') : a === 'account' ? t('sources', 'your account') : a === 'bundled' ? t('sources', 'bundled with the app') : a === 'forbidden' ? t('sources', 'not used (terms)') : t('sources', 'free, no key')
const ROW = 22, HEAD = 26, GAP = 10

function withAlpha(hex: string, a: number) {
  const x = hex.replace('#', '')
  return `rgba(${parseInt(x.slice(0, 2), 16)},${parseInt(x.slice(2, 4), 16)},${parseInt(x.slice(4, 6), 16)},${(a / 255).toFixed(3)})`
}

/** Widget sections whose widgets read sources of their own (page ids "widgets/<id>" in the sources' `pages`). */
const WIDGET_SECTIONS: [string, string][] = [['equities', 'Equities'], ['investors', 'Investors'], ['useconomy', 'US economy'], ['rail-freight', 'Rail Freight']]

export default function DataMapPage() {
  useThemeRevision()
  const c = pal()
  const root = useRef<HTMLDivElement>(null)
  const scroller = useRef<HTMLDivElement>(null)
  const { w: pw } = useSize(root)
  const { w } = useSize(scroller)
  const phone = pw > 0 && pw < 760
  // a finger does not hover: on a phone, or a touch screen (iPad, Android tablet, DW_TOUCH_SIM), a tap lights the
  // node's links (a second tap, or a tap on the background, clears them) and shows its tooltip (Qt tapMode)
  const tapMode = phone || touchEnabled()
  const { data, reload } = useRpc<{ sources: SourceRow[] }>('sources.page', null, [])
  useEvent('sources', reload)
  useEvent('retail', reload)   // Myfxbook's dot is its account's state
  const forced = hook('DW_DATAMAP_HOVER')
  const [hover, setHover] = useState(forced ?? '')
  const [query, setQuery] = useState(hook('DW_DATAMAP_SEARCH') ?? '')
  const [at, setAt] = useState(0)
  const [tip, setTip] = useState<{ x: number; y: number; text: string } | null>(null)

  // the graph's nodes (registry + local inputs), grouped by the tab of the first page each feeds
  const model = useMemo(() => {
    const tabs = TABS.filter((tb) => tb.id !== 'sources' && !tb.custom).map((tb) => ({ id: tb.id, label: t('nav', tb.label).toUpperCase() }))
    const subs: Sub[] = []
    const subIndex = new Map<string, number>()
    for (const tb of TABS) if (tb.id !== 'sources' && !tb.custom) for (const s of tb.subs) { subIndex.set(`${tb.id}/${s.id}`, subs.length); subs.push({ page: `${tb.id}/${s.id}`, tab: tb.id, label: t('nav', s.label) }) }
    // the widget-only sections (ui/widgets/*/index.ts): their sources feed "widgets/<section>", a column of its own
    tabs.push({ id: 'widgets', label: t('nav', 'Widgets').toUpperCase() })
    for (const [id, label] of WIDGET_SECTIONS) { subIndex.set(`widgets/${id}`, subs.length); subs.push({ page: `widgets/${id}`, tab: 'widgets', label: t('widgets', label) }) }
    const tabOrder = tabs.map((x) => x.id)
    const rows = data?.sources ?? []
    const byId = new Map(rows.map((r) => [r.id, r]))
    const src: Src[] = []
    const byNode = new Map<string, number>()
    for (const r of rows) {
      if (r.access === 'forbidden') continue
      const node = NODE[r.id] ?? r.id
      const k = byNode.get(node)
      if (k !== undefined) { src[k].feeds.push(r.id); for (const p of r.pages) if (!src[k].pages.includes(p)) src[k].pages.push(p); continue }
      byNode.set(node, src.length)
      src.push({ id: node, name: shown(r.publisher), publisher: shown(r.publisher), data: shown(r.data), terms: shown(r.terms), access: r.access, pages: [...r.pages], group: '', local: false, feeds: [r.id], y: 0 })
    }
    for (const x of src) {
      const m = byId.get(x.id)
      if (!m) continue
      x.publisher = x.name = shown(m.publisher); x.data = shown(m.data); x.terms = shown(m.terms); x.access = m.access
      // the institution's main declaration (its data feed) also gives the node its home page, whatever order the
      // feeds were registered in (the Qt app: Bank of Canada, BoE, ECB and the Fed under ECONOMY, not NEWS)
      x.pages = [...m.pages, ...x.pages.filter((p) => !m.pages.includes(p))]
      const home = HOME[x.id]
      if (home && x.pages.includes(home)) x.pages = [home, ...x.pages.filter((p) => p !== home)]
    }
    for (const l of LOCALS) src.push({ id: l.id, name: t('sources', l.name), publisher: t('sources', l.name), data: t('sources', l.data), terms: '', access: 'bundled', pages: l.pages, group: '', local: true, feeds: [], y: 0 })
    const unknown: string[] = []
    for (const s of src) {
      for (const p of s.pages) if (!subIndex.has(p) && !unknown.includes(`${s.id} → ${p}`)) unknown.push(`${s.id} → ${p}`)
      s.group = s.pages.find((p) => subIndex.has(p))?.split('/')[0] ?? tabOrder[0]
      if (s.local) s.group = 'local'
      const par = s.name.indexOf(' (')
      if (par > 8) s.name = s.name.slice(0, par)
    }
    const first = (s: Src) => Math.min(1 << 20, ...s.pages.filter((p) => subIndex.has(p)).map((p) => subIndex.get(p)!))
    src.sort((a, b) => {
      const ga = a.group === 'local' ? 99 : tabOrder.indexOf(a.group), gb = b.group === 'local' ? 99 : tabOrder.indexOf(b.group)
      if (ga !== gb) return ga - gb
      if (first(a) !== first(b)) return first(a) - first(b)
      return a.name.localeCompare(b.name, undefined, { sensitivity: 'base' })
    })
    let groups = 0, g = ''
    for (const s of src) if (s.group !== g) { g = s.group; groups++ }
    const height = 20 + src.length * ROW + groups * (HEAD + GAP) + 20
    return { tabs, subs, subIndex, src, unknown, height, byId }
  }, [data])
  const { tabs, subs, subIndex, src, unknown, height, byId } = model
  // DW_DATAMAP_DUMP=<file>: the links as text (group | node | pages), the Qt app's format, to compare both apps' graphs
  useEffect(() => {
    const file = hook('DW_DATAMAP_DUMP')
    if (!file || !data) return
    const text = src.map((s) => `${s.group} | ${s.id} | ${s.pages.join(', ')}\n`).join('') + `unknown: ${unknown.join(', ')}\n`
    call('sources.graphDump', { file, text }).catch(() => {})
  }, [model])

  const nodeStatus = (s: Src): St => {
    if (s.local) return 'local'
    let active = false, failing = false, allOff = true
    for (const f of s.feeds) {
      const st = byId.get(f)?.effectiveStatus ?? 'waiting'
      if (st !== 'disabled') allOff = false
      if (st === 'failing') failing = true
      if (st === 'active') active = true
    }
    return allOff ? 'disabled' : failing ? 'failing' : active ? 'active' : 'waiting'
  }
  // search: every word must match, in French or its English form
  const q = fold(query.trim())
  const matchIds = useMemo(() => {
    const out = new Set<string>()
    if (!q) return out
    for (const s of src) {
      let hay = `${s.name} ${s.publisher} ${s.id} ${s.data}`
      for (const f of s.feeds) { const r = byId.get(f); if (r) hay += ` ${r.publisher} ${r.data} ${f}` }
      const h = fold(hay)
      if (q.split(' ').filter(Boolean).every((wd) => [wd, ...(FR_FORMS[wd] ?? [])].some((x) => h.includes(x)))) out.add(s.id)
    }
    return out
  }, [q, src])
  const matchPages = useMemo(() => { const p = new Set<string>(); for (const s of src) if (matchIds.has(s.id)) s.pages.forEach((x) => p.add(x)); return p }, [matchIds, src])

  // layout
  const L = useMemo(() => {
    const W = w
    let leftW = Math.max(250, Math.min(400, W * 0.3)), rightW = Math.max(200, Math.min(320, W * 0.24)), leftX = 8
    if (phone) { leftW = W * 0.5; rightW = W * 0.4; leftX = 0 }
    const rightX = W - rightW - (phone ? 0 : 8)
    const rects = new Map<string, { x: number; y: number; w: number; h: number }>()
    let y = 20, g = ''
    for (const s of src) {
      if (s.group !== g) { g = s.group; y += (g === src[0]?.group ? 0 : GAP) + HEAD }
      rects.set('s:' + s.id, { x: leftX, y, w: leftW, h: ROW - 3 }); s.y = y
      y += ROW
    }
    const rows = subs.length + tabs.length
    const step = Math.max(ROW + 4, (y - 20 - tabs.length * GAP) / Math.max(1, rows))
    const ind = phone ? 6 : 14
    y = 20
    for (const tb of tabs) {
      rects.set('t:' + tb.id, { x: rightX, y, w: rightW, h: step - 3 }); y += step
      for (const s of subs) if (s.tab === tb.id) { rects.set('p:' + s.page, { x: rightX + ind, y, w: rightW - ind, h: step - 5 }); y += step }
      y += GAP
    }
    return { rects, leftX, rightX, bottom: y + 20 }
  }, [w, src, subs, tabs, phone])

  const searching = !hover && !!q
  const lit = (s: Src) => searching ? matchIds.has(s.id) : !hover || hover === s.id || s.pages.some((p) => p === hover || p.split('/')[0] === hover)
  const litSub = (sub: Sub) => searching ? matchPages.has(sub.page) : !hover || hover === sub.page || hover === sub.tab || src.some((s) => s.id === hover && s.pages.includes(sub.page))
  const litLink = (s: Src, page: string) => searching ? matchIds.has(s.id) : !hover || hover === s.id || hover === page || hover === page.split('/')[0]
  const focus = !!hover || !!q

  const ref = useCanvas((g, W, H) => {
    g.fillStyle = c.bg; g.fillRect(0, 0, W, H)
    const R = L.rects
    const link = (s: Src, page: string, a: number, lw: number) => {
      const sr = R.get('s:' + s.id), pr = R.get('p:' + page)
      if (!sr || !pr) return
      const ax = sr.x + sr.w, ay = sr.y + sr.h / 2, bx = pr.x, by = pr.y + pr.h / 2, dx = (bx - ax) * 0.5
      g.strokeStyle = withAlpha(tabColour(page.split('/')[0]).startsWith('#') ? tabColour(page.split('/')[0]) : '#888888', a)
      g.lineWidth = lw; g.setLineDash(s.local ? [4, 3] : [])
      g.beginPath(); g.moveTo(ax, ay); g.bezierCurveTo(ax + dx, ay, bx - dx, by, bx, by); g.stroke()
    }
    // every link at rest (dimmed behind the lit ones), then the lit ones
    for (const s of src) for (const p of s.pages) if (subIndex.has(p)) link(s, p, focus ? 14 : 70, 1.1)
    if (focus) for (const s of src) for (const p of s.pages) if (subIndex.has(p) && litLink(s, p)) link(s, p, 220, 1.8)
    g.setLineDash([])
    const ell = (s: string, maxW: number) => { if (g.measureText(s).width <= maxW) return s; let x = s; while (x && g.measureText(x + '…').width > maxW) x = x.slice(0, -1); return x + '…' }
    // left: group headers and sources
    let grp = ''
    for (const s of src) {
      const r = R.get('s:' + s.id)!
      if (s.group !== grp) {
        grp = s.group
        const gc = grp === 'local' ? c.accentText : tabColour(grp)
        let label = grp === 'local' ? t('sources', 'LOCAL, NOT FROM THE NETWORK') : t('sources', 'MAINLY FOR %1', tabs.find((x) => x.id === grp)?.label ?? grp)
        const count = '  ·  ' + src.filter((x) => x.group === grp).length
        g.font = `700 9px ${FONT.mono}`; (g as any).letterSpacing = '1.6px'; g.fillStyle = gc; g.textBaseline = 'middle'
        if (phone) label = ell(label, r.w - g.measureText(count).width)
        g.fillText(label + count, L.leftX, r.y - HEAD + 4 + (HEAD - 6) / 2)
      }
      const on = lit(s), st = nodeStatus(s), found = searching && matchIds.has(s.id)
      g.globalAlpha = focus && !on ? 0.35 : 1
      g.beginPath(); (g as any).roundRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 3)
      g.fillStyle = hover === s.id ? c.panelAlt : c.panel; g.fill()
      g.strokeStyle = hover === s.id || found ? c.accent : c.border; g.lineWidth = 1; g.setLineDash(s.local ? [4, 3] : []); g.stroke(); g.setLineDash([])
      const sc = statusColour(st)
      g.beginPath(); g.arc(r.x + 10, r.y + r.h / 2, 3.2, 0, Math.PI * 2)
      if (st === 'waiting') { g.strokeStyle = sc; g.stroke() } else { g.fillStyle = sc; g.fill() }
      const fed = s.pages.filter((p) => subIndex.has(p)).length
      g.font = `400 9px ${FONT.mono}`; (g as any).letterSpacing = '0px'; g.fillStyle = c.textMute; g.textAlign = 'right'
      g.fillText(String(fed), r.x + r.w - 8, r.y + r.h / 2)
      g.textAlign = 'left'; g.font = `400 11px ${FONT.sans}`; g.fillStyle = on ? c.text : c.textDim
      g.fillText(ell(s.name, r.w - 48), r.x + 20, r.y + r.h / 2)
      g.globalAlpha = 1
    }
    // right: tabs and sub-tabs
    for (const tb of tabs) {
      const r = R.get('t:' + tb.id)!
      const on = !focus || hover === tb.id || subs.some((s) => s.tab === tb.id && litSub(s))
      g.globalAlpha = on ? 1 : 0.4
      g.fillStyle = tabColour(tb.id); g.beginPath(); (g as any).roundRect(r.x, r.y + 3, 4, r.h - 6, 2); g.fill()
      g.font = `700 10px ${FONT.mono}`; (g as any).letterSpacing = '2px'; g.fillText(tb.label, r.x + 12, r.y + r.h / 2)
      g.globalAlpha = 1
    }
    ;(g as any).letterSpacing = '0px'
    for (const s of subs) {
      const r = R.get('p:' + s.page)!
      const on = litSub(s)
      const n = src.filter((x) => x.pages.includes(s.page)).length
      g.globalAlpha = focus && !on ? 0.35 : 1
      g.beginPath(); (g as any).roundRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 3)
      g.fillStyle = hover === s.page ? c.panelAlt : c.panel; g.fill(); g.strokeStyle = hover === s.page ? c.accent : c.border; g.stroke()
      g.fillStyle = tabColour(s.tab); g.beginPath(); g.arc(r.x + 9, r.y + r.h / 2, 2.6, 0, Math.PI * 2); g.fill()
      const pad = phone ? 20 : 30
      g.font = `400 11px ${FONT.sans}`; g.fillStyle = on ? c.text : c.textDim; g.fillText(ell(s.label, r.w - 20 - pad), r.x + 18, r.y + r.h / 2)
      g.font = `400 9px ${FONT.mono}`; g.fillStyle = n === 0 ? c.warn : c.textMute; g.textAlign = 'right'; g.fillText(String(n), r.x + r.w - 8, r.y + r.h / 2); g.textAlign = 'left'
      g.globalAlpha = 1
    }
  }, [L, hover, q, matchIds, data, phone, w])

  const hitTest = (x: number, y: number) => {
    const inside = (r?: { x: number; y: number; w: number; h: number }) => !!r && x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
    for (const s of src) if (inside(L.rects.get('s:' + s.id))) return s.id
    for (const s of subs) if (inside(L.rects.get('p:' + s.page))) return s.page
    for (const tb of tabs) if (inside(L.rects.get('t:' + tb.id))) return tb.id
    return ''
  }
  const tipText = (h: string) => {
    const s = src.find((x) => x.id === h)
    if (s) {
      const st = nodeStatus(s)
      const pages = s.pages.filter((p) => subIndex.has(p)).map((p) => { const sub = subs[subIndex.get(p)!]; return (tabs.find((x) => x.id === sub.tab)?.label ?? '') + ' › ' + sub.label })
      let feeds = ''
      if (s.feeds.length >= 2) {
        const l = s.feeds.map((f) => { const r = byId.get(f); if (!r) return ''; const d = shown(r.data); return '· ' + (d.length > 90 ? d.slice(0, 90) + '…' : d) + ' — ' + statusText((r.effectiveStatus as St)) }).filter(Boolean)
        feeds = t('sources', 'Feeds:') + '\n' + l.join('\n') + '\n'
      }
      return `${s.publisher}\n${s.data}\n\n${t('sources', 'Access: %1', s.local ? t('sources', 'on this computer') : accessText(s.access))}\n${t('sources', 'Status: %1', statusText(st))}\n${feeds}${s.terms ? t('sources', 'Terms: %1', s.terms) + '\n' : ''}\n${t('sources', 'Used by')}\n${pages.join('\n')}`
    }
    const sub = subs.find((x) => x.page === h)
    if (sub) {
      const names = src.filter((x) => x.pages.includes(sub.page)).map((x) => x.name)
      return `${sub.label}\n${names.length ? tn('sources', '%n source(s): ', names.length) + names.join(', ') : t('sources', 'No outside source.')}`
    }
    return ''
  }
  const matches = useMemo(() => src.filter((s) => matchIds.has(s.id)).map((s) => s.y).sort((a, b) => a - b), [matchIds, src, L])
  useEffect(() => {   // keep the match a third down the view, so the links leaving it stay visible
    if (!matches.length || !scroller.current) return
    scroller.current.scrollTop = Math.max(0, matches[at % matches.length] - scroller.current.clientHeight / 3)
  }, [matches, at])
  const found = !q ? '' : !matches.length ? t('sources', 'no source') : tn('sources', '%n source(s)', matches.length)
  // a node is one publisher: its feeds (the Sources tab lists each one) are counted apart
  const counts = t('sources', '%1 publishers (%2 feeds)  ·  %3 sub-tabs  ·  %4 links', src.filter((s) => !s.local).length,
    src.reduce((a, s) => a + s.feeds.length, 0), subs.length, src.reduce((a, s) => a + s.pages.filter((p) => subIndex.has(p)).length, 0))
  const search = <input className="src-input" placeholder={t('sources', 'Search a source…')} value={query} onChange={(e) => { setQuery(e.target.value); setAt(0) }}
    onKeyDown={(e) => { if (e.key === 'Enter' && matches.length) setAt((a) => (a + 1) % matches.length) }}
    style={phone ? { width: '100%', height: 36, padding: '4px 8px' } : { width: 240, padding: '4px 8px' }} />
  const dot = (col: string, text: string, hollow = false) => (
    <span style={{ font: '10px var(--mono)', color: c.textDim, whiteSpace: 'nowrap' }}><span style={{ color: col }}>{hollow ? '○' : '●'}</span>&nbsp;{text}</span>
  )
  return (
    <div ref={root} className="map-page" style={{ background: c.bg }}>
      <div style={{ display: 'flex', alignItems: 'center', gap: 12, minWidth: 0 }}>
        <span style={{ font: '700 13px var(--mono)', letterSpacing: 1.7, color: c.accentText, whiteSpace: 'nowrap' }}>{t('sources', 'SOURCES GRAPH')}</span>
        <span title={t('sources', 'where Deepwater\'s data comes from, and which tabs use it')} style={{ font: '11px var(--mono)', color: c.textDim, flex: 1, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
          {t('sources', 'where Deepwater\'s data comes from, and which tabs use it')}</span>
        {phone ? null : <><span style={{ font: '10px var(--mono)', color: q && !matches.length ? c.warn : c.textDim }}>{found}</span>{search}<span style={{ font: '10px var(--mono)', color: c.textDim, whiteSpace: 'pre' }}>{counts}</span></>}
      </div>
      {phone ? <>{search}<div style={{ display: 'flex', gap: 12 }}><span style={{ font: '10px var(--mono)', color: q && !matches.length ? c.warn : c.textDim }}>{found}</span><span style={{ flex: 1 }} /><span style={{ font: '10px var(--mono)', color: c.textDim, whiteSpace: 'pre' }}>{counts}</span></div></> : null}
      <div style={{ display: 'flex', gap: phone ? 8 : 16, alignItems: 'center' }}>
        {dot(c.up, statusText('active'))}{dot(c.down, statusText('failing'))}{dot(c.textDim, statusText('waiting'), true)}{dot(c.textMute, statusText('disabled'))}{dot(c.accentText, statusText('local'))}
        <span style={{ flex: 1 }} />
        {phone ? null : <span title={t('sources', 'The number on a source is how many sub-tabs it feeds; on a sub-tab, how many sources it reads.')}
          style={{ font: '11px var(--sans)', color: c.textMute, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{t('sources', 'Hover a source or a tab to follow its links')}</span>}
      </div>
      <div ref={scroller} className={`map-scroll${phone ? ' phone' : ''}`}>
        <canvas ref={ref} style={{ display: 'block', width: '100%', height: Math.max(height, L.bottom) }}
          onMouseMove={(e) => {
            if (forced || tapMode) return
            const b = e.currentTarget.getBoundingClientRect(), h = hitTest(e.clientX - b.left, e.clientY - b.top)
            if (h !== hover) setHover(h)
            e.currentTarget.style.cursor = h ? 'pointer' : 'default'
            const tx = tipText(h)
            setTip(tx ? { x: e.clientX, y: e.clientY, text: tx } : null)
          }}
          onMouseLeave={() => { if (!forced) { setHover(''); setTip(null) } }}
          onClick={(e) => {   // a finger does not hover: a tap lights the node's links and shows its tooltip
            if (!tapMode) return
            const b = e.currentTarget.getBoundingClientRect(), h = hitTest(e.clientX - b.left, e.clientY - b.top)
            const nh = h === hover ? '' : h
            setHover(nh)
            const tx = tipText(nh)
            setTip(tx ? { x: e.clientX, y: e.clientY, text: tx } : null)
          }} />
      </div>
      {unknown.length ? <div style={{ font: '10px var(--mono)', color: c.warn }}>{t('sources', 'Declared pages not in the navigation: %1', unknown.join(', '))}</div> : null}
      {tip ? createPortal(<TipBox x={tip.x} y={tip.y}>{tip.text}</TipBox>, document.body) : null}
    </div>
  )
}
