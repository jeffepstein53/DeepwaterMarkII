// News › Bank Research (port of the Qt app's src/pages/news/bank-research): banks' research notes (left), the rotating
// globe with the banks' head offices or the PDF viewer (centre), the registry of systemic banks with their total
// assets from SEC EDGAR (right). Page hooks (URL ?K=V or env): DW_BANKRES_OPEN=<row> opens that note,
// DW_BANKRES_HOVER=<row> shows a row hovered, DW_BANKRES_SCROLL=<px> scrolls the PDF, DW_BANKRES_TAB=<0..3>,
// DW_GLOBE_LON=<deg> freezes the globe.
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { openWebLink } from '../../../core/ipc'
import { hook, useInterval, useAnimationFrame, usePageActive, usePageFocused, useShownEvent } from '../../../core/page'
import { useThemeRevision } from '../../../core/theme'
import { banks as banksApi, research, typeLabel, type Bank, type Note, type Assets, type Filing, type ResearchInfo } from '../../../api/banks'
import { PopupMenu, type MenuItem } from '../../positioning/kit/kit'
import { Canvas, useWidget, useSize, compact } from '../kit/painted'
import { M, qdate } from '../kit/qt'
import { Strip, DropButton, NoteList, LeftFrame, Registry, registryFullHeight, tb } from './columns'
import { Globe } from './globe'
import { PdfPanel } from './PdfPanel'
import { blink, look } from './look'
import '../news.css'

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!))

// ================================================================================================ left column
interface LeftProps {
  w: number; h: number; phone: boolean; all: Bank[]; notes: Note[]; info: ResearchInfo | null; filings: Filing[]
  bank: string; setBank: (id: string) => void; tab: number; setTab: (i: number) => void; selected: string
  onOpen: (id: string) => void; listRef: React.MutableRefObject<NoteList | null>; footer: string
}
function LeftColumn(p: LeftProps) {
  const frame = useWidget(() => new LeftFrame())
  const banksDrop = useWidget(() => new DropButton())
  const typesDrop = useWidget(() => new DropButton())
  const list = useWidget(() => new NoteList())
  const [type, setType] = useState('')
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null)
  const box = useRef<HTMLDivElement>(null)
  const shownView = useRef('')
  p.listRef.current = list
  useEffect(() => { const f = () => frame.update(); blink.subs.add(f); return () => { blink.subs.delete(f) } }, [frame])
  frame.tab = p.tab; frame.phone = p.phone; frame.footerText = p.footer
  frame.publishedToday = p.info?.publishedToday ?? 0; frame.librarySize = p.info?.librarySize ?? 0
  frame.onTab = p.setTab
  list.onOpen = p.onOpen
  list.selected = p.selected
  useEffect(() => { list.update() })
  const byId = useMemo(() => new Map(p.all.map((b) => [b.id, b])), [p.all])
  list.bankOf = (id) => byId.get(id)
  // dropdown items
  useEffect(() => {
    const bl = [tb('ALL BANKS')], bk = ['']
    for (const b of p.all) if (b.research === 'full' || p.notes.some((n) => n.bankId === b.id)) { bl.push(b.researchName || b.name); bk.push(b.id) }
    for (const b of p.all) if (b.research === 'linkOnly' && !bk.includes(b.id)) { bl.push(b.name + tb('  (LINK)')); bk.push(b.id) }
    if (p.bank && !bk.includes(p.bank)) { const b = byId.get(p.bank); bl.push(b ? b.name : p.bank); bk.push(p.bank) }
    banksDrop.setItems(bl, bk); banksDrop.setCurrentKey(p.bank)
    const tl = [tb('ALL PUBLICATIONS')], tk = ['']
    for (const t0 of p.info?.types ?? []) { tl.push(typeLabel(t0, true)); tk.push(t0) }
    typesDrop.setItems(tl, tk); typesDrop.setCurrentKey(type)
  }, [p.all, p.notes, p.info, p.bank, type, byId, banksDrop, typesDrop])
  // the list
  useEffect(() => {
    if (p.tab > 1) return
    const lst = p.notes.filter((n) => (!p.bank || n.bankId === p.bank) && (!type || n.type === type) && (p.tab !== 1 || n.type === 'SNAP' || n.type === 'OPINION'))
    const view = `${p.bank}|${type}|${p.tab}`
    const same = view === shownView.current
    shownView.current = view
    list.setNotes(lst)
    if (!lst.length) {
      const b = byId.get(p.bank)
      if (b && b.research !== 'full')
        list.setEmpty(tb('NO NOTES FROM %1', b.name), b.research === 'none' ? tb('%1 is in the registry only: Deepwater reads no research from it.', b.legalName)
          : tb('Deepwater does not read this bank\'s notes. %1.', b.researchWhyText), b.researchUrl ? tb('OPEN %1 ↗', b.researchName) : '', b.researchUrl)
      else list.setEmpty((p.info?.librarySize ?? 0) ? tb('NO NOTE MATCHES THE FILTERS') : tb("LOADING THE BANKS' NOTES"), (p.info?.librarySize ?? 0) ? '' : tb('Reading ING THINK (RSS and article listings).'), '', '')
    }
    if (!same) list.scroll.set(0)
  }, [p.notes, p.bank, type, p.tab, p.info, list, byId])
  const openDrop = (d: DropButton, x: number, y: number, pick: (k: string) => void) => {
    const r = box.current?.getBoundingClientRect()
    setMenu({ x: (r?.left ?? 0) + x, y: (r?.top ?? 0) + y, items: d.labels.map((l, i) => ({ label: l, checked: i === d.cur, onPick: () => { d.cur = i; d.update(); pick(d.keys[i]) } })) })
  }
  const d = frame.dy()
  const bh = p.phone ? 34 : 28
  const dw = Math.floor((p.w - 9 - 9 - 7) / 2)
  banksDrop.onOpen = () => openDrop(banksDrop, 9, 89 + d + bh + 2, (k) => p.setBank(k))
  typesDrop.onOpen = () => openDrop(typesDrop, 9 + dw + 7, 89 + d + bh + 2, (k) => setType(k))
  frame.w = p.w; frame.h = p.h
  const fh = frame.footerHeight()
  const listTop = p.tab >= 2 ? 37 + d : 123 + d + (bh - 28)
  const html = useMemo(() => {
    if (p.tab === 2) {
      const row = (b: Bank, state: string, color: string) => {
        const link = b.researchUrl ? `<br><a data-href="${esc(b.researchUrl)}" style="color:${M('#d1c497')}">${esc(new URL(b.researchUrl).host)} ↗</a>` : ''
        return `<tr><td width=64 style="color:${M(color)};font-weight:bold">${esc(state)}</td><td><span style="color:${M('#fefdf8')};font-weight:bold">${esc(b.researchName)}</span><br><span style="color:${M('#7d7a72')}">${esc(b.researchWhyText)}</span>${link}</td></tr>`
      }
      let h = `<div class="h" style="color:${M('#e1d5a6')}">${esc(tb('RESEARCH SOURCES'))}</div><div style="color:${M('#7d7a72')}">${esc(tb('READ = notes cached and forecasts parsed (terms allow reuse with attribution). LINK = the bank\'s terms forbid reproduction: only a link. NONE = terms forbid automated access, deep links or citing. Terms read 2026-11-14.'))}</div><br><table>`
      for (const b of p.all.filter((x) => x.research === 'full')) h += row(b, tb('READ'), '#7eb8ab')
      for (const b of p.all.filter((x) => x.research === 'linkOnly')) h += row(b, tb('LINK'), '#c7b691')
      for (const b of p.all.filter((x) => x.research === 'excluded')) h += row(b, tb('NONE'), '#bb7373')
      h += `</table><br><div class="h" style="color:${M('#e1d5a6')}">${esc(tb('PODCASTS AND VIDEOS'))}</div><div style="color:${M('#7d7a72')}">${esc(tb('J.P. Morgan, Bank of America, Goldman Sachs and Morgan Stanley: their public podcast feeds (At Any Rate, Global Data Pod, Global Research Unlocked, Exchanges, The Markets, Thoughts on the Market) and YouTube channels. Titles, dates, short summaries and a link, as a podcast app lists them; the episode or video opens on its host.'))}</div><br>`
      h += `<br><div class="h" style="color:${M('#e1d5a6')}">${esc(tb('REGISTRY'))}</div><br><div style="color:${M('#7d7a72')}">${tb('Total assets: latest <i>Assets</i> fact of each bank\'s SEC filings (10-K / 10-Q, 20-F, 40-F / 6-K) from <a href=\'https://www.sec.gov/edgar/sec-api-documentation\'>SEC EDGAR XBRL</a>, in the filing currency. G-SIB flags: FSB list of November 2024, bundled by hand (fsb.org refuses automated requests).').replace(/<a href='([^']+)'>/, `<a data-href="$1" style="color:${M('#d1c497')}">`)}</div>`
      return h
    }
    if (p.tab === 3) {
      let h = `<div class="h" style="color:${M('#e1d5a6')}">${esc(tb('SEC EDGAR FILINGS'))}</div><br>`
      if (!p.filings.length) h += `<div style="color:${M('#7d7a72')}">${esc(tb('Loading the registry banks\' filings from data.sec.gov…'))}</div>`
      h += '<table>'
      p.filings.slice(0, 120).forEach((f) => {
        const b = byId.get(f.bankId)
        h += `<tr><td width=48 style="color:${M('#54534c')};padding:4px 6px 5px 0">${f.filed ? esc(qdate(f.filed, 'dd MMM').toUpperCase()) : ''}</td><td width=58 style="color:${M('#d1c497')};font-weight:bold;padding:4px 6px 5px 0">${esc(f.form)}</td><td style="padding:4px 6px 5px 0"><a data-href="${esc(f.url)}" style="color:${M('#fefdf8')}">${esc(b ? b.name : f.bankId)}</a><br><span style="color:${M('#6b685f')}">${esc((f.description || f.form).slice(0, 80))}</span></td></tr>`
      })
      return h + '</table>'
    }
    return ''
  }, [p.tab, p.all, p.filings, byId])
  const onText = (e: React.MouseEvent) => {
    const a = (e.target as HTMLElement).closest('a')
    const href = a?.getAttribute('data-href') ?? ''
    if (href.startsWith('https://')) openWebLink(href)
  }
  return (
    <div ref={box} style={{ position: 'relative', width: p.w, height: p.h }}>
      <Canvas widget={frame} style={{ position: 'absolute', inset: 0, width: '100%', height: '100%' }} />
      {p.tab <= 1 ? <>
        <Canvas widget={banksDrop} style={{ position: 'absolute', left: 9, top: 89 + d, width: dw, height: bh }} />
        <Canvas widget={typesDrop} style={{ position: 'absolute', left: 9 + dw + 7, top: 89 + d, width: p.w - 9 - (9 + dw + 7), height: bh }} />
        <Canvas widget={list} style={{ position: 'absolute', left: 0, top: listTop, width: p.w - 1, height: Math.max(0, p.h - listTop - fh) }} />
      </> : (
        <div className="nw-brtext nw-scroll" onClick={onText} style={{ left: 0, top: 82 + d, width: p.w - 1, height: Math.max(0, p.h - 82 - d - fh), background: look.leftBg(), color: M('#a6a59f') }}
          dangerouslySetInnerHTML={{ __html: html }} />
      )}
      {menu ? <PopupMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} /> : null}
    </div>
  )
}

// ================================================================================================ the page
export default function BankResearchPage() {
  useThemeRevision()
  const active = usePageActive()
  const focused = usePageFocused()   // Escape: the split view's other pane keeps its own
  const [root, W, H] = useSize<HTMLDivElement>()
  const strip = useWidget(() => new Strip())
  const registry = useWidget(() => new Registry())
  const globe = useWidget(() => { const lon = hook('DW_GLOBE_LON'); return new Globe(lon != null && lon !== '' ? +lon : null) })
  const [all, setAll] = useState<Bank[]>([])
  const [notes, setNotes] = useState<Note[]>([])
  const [info, setInfo] = useState<ResearchInfo | null>(null)
  const [filings, setFilings] = useState<Filing[]>([])
  const [bank, setBankState] = useState('')
  const [tab, setTab] = useState(() => { const t0 = hook('DW_BANKRES_TAB'); return t0 != null && t0 !== '' ? Math.max(0, Math.min(3, +t0)) : 0 })
  const [open, setOpen] = useState<Note | null>(null)
  const listRef = useRef<NoteList | null>(null)
  const hooksDone = useRef(false)
  const scrollHook = useRef<number | undefined>(undefined)

  const loadNotes = useCallback(() => {
    research.notes('').then(setNotes).catch(() => {})
    research.info().then(setInfo).catch(() => {})
  }, [])
  const loadAssets = useCallback(() => { banksApi.assets().then((a) => { registry.assets = a.assets as Record<string, Assets>; registry.update() }).catch(() => {}) }, [registry])
  useEffect(() => {
    banksApi.list({}).then((l) => {
      setAll(l)
      const sys = l.filter((b) => b.systemic)
      registry.banks = sys; registry.update()
      globe.setBanks(sys)
      strip.badge = tb('%1 INSTITUTIONS · %2 REGIONS · SEC EDGAR', sys.length, new Set(sys.map((b) => b.region)).size); strip.update()
    }).catch(() => {})
  }, [registry, globe, strip])
  // what a first visit needs, also when the page is built hidden ahead of it (the Qt page's preload())
  useEffect(() => { research.refresh().catch(() => {}); loadNotes(); loadAssets() }, [loadNotes, loadAssets])
  useEffect(() => {
    if (!active) return
    research.refresh().catch(() => {})
    loadNotes(); loadAssets()
  }, [active, loadNotes, loadAssets])
  useEffect(() => { if (tab === 3) banksApi.filings().then(setFilings).catch(() => {}) }, [tab])
  useShownEvent('research', loadNotes)
  useShownEvent<{ kind: string }>('banks', (e) => { if (e?.kind === 'assets') loadAssets(); else if (e?.kind === 'filings') { banksApi.filings().then(setFilings).catch(() => {}); loadNotes() } })

  // blink (500 ms) and the globe (15 fps)
  useInterval(() => { blink.on = !blink.on; strip.update(); registry.update(); blink.subs.forEach((f) => f()) }, 500)
  const lastT = useRef(0)
  useAnimationFrame((t) => { const dt = lastT.current ? t - lastT.current : 66; lastT.current = t; globe.tick(dt) }, 15, !open)
  useEffect(() => { if (!active || open) lastT.current = 0 }, [active, open])

  const setBank = (id: string) => { setBankState(id); registry.selected = id; registry.update(); globe.selected = id; globe.update() }
  const selectBank = (id: string) => { if (tab > 1) setTab(0); setBank(id) }
  registry.onClick = selectBank
  globe.onBank = selectBank
  const openNote = useCallback((id: string) => {
    const n = notes.find((x) => x.id === id)
    if (!n) return
    if (n.type === 'PODCAST' || n.type === 'VIDEO') { openWebLink(n.url); return }
    globe.paused = true
    setOpen(n)
  }, [notes, globe])
  const closeNote = useCallback(() => { setOpen(null); globe.paused = false }, [globe])
  useEffect(() => {
    if (!focused || !open) return
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape') closeNote() }
    window.addEventListener('keydown', k)
    return () => window.removeEventListener('keydown', k)
  }, [focused, open, closeNote])

  // hooks
  useEffect(() => {
    if (hooksDone.current || !notes.length || !listRef.current?.notes.length) return
    const lst = listRef.current
    const hv = hook('DW_BANKRES_HOVER')
    if (hv != null && hv !== '' && lst.notes[+hv]) { lst.forcedHover = +hv; lst.update(); hooksDone.current = true }
    const op = hook('DW_BANKRES_OPEN')
    if (op != null && op !== '' && lst.notes[+op]) {
      hooksDone.current = true
      const sc = hook('DW_BANKRES_SCROLL'); if (sc) scrollHook.current = +sc
      const n = lst.notes[+op]
      if (n.type === 'PODCAST' || n.type === 'VIDEO') openWebLink(n.url); else { globe.paused = true; setOpen(n) }
    }
  })

  const footer = useMemo(() => {
    const names = all.filter((b) => b.research === 'full').map((b) => b.researchName)
    return names.join(' · ') + tb(' — THE BANKS\' OWN PUBLISHED PDFS, REUSED WITH ATTRIBUTION (© ING BANK N.V.) · ')
      + tb('%1 BANKS LINKED ONLY AND %2 EXCLUDED BY THEIR TERMS: SEE DATA · ASSETS: SEC EDGAR XBRL', all.filter((b) => b.research === 'linkOnly').length, all.filter((b) => b.research === 'excluded').length)
  }, [all])

  // ------------------------------------------------------------------------------------------------ layout
  const phone = compact(W)
  const leftW = Math.max(300, Math.min(480, Math.round(W * 0.22625)))
  const rightW = Math.max(270, Math.min(420, Math.round(W * 0.21125)))
  const bankObj = open ? all.find((b) => b.id === open.bankId) : undefined
  const left = (w: number, h: number) => (
    <LeftColumn w={w} h={h} phone={phone} all={all} notes={notes} info={info} filings={filings} bank={bank} setBank={setBank} tab={tab}
      setTab={(i) => setTab(i)} selected={open?.id ?? ''} onOpen={openNote} listRef={listRef} footer={footer} />
  )
  let content: React.ReactNode = null
  if (W > 0 && H > 0) {
    if (phone) {
      const vh = H - 37
      const leftH = Math.max(480, vh - 90), globeH = Math.max(300, Math.min(420, Math.round(W * 0.85))), regH = registryFullHeight()
      content = <>
        <div className="nw-scroll" style={{ position: 'absolute', left: 0, top: 37, width: W, height: vh }}>
          <div style={{ position: 'relative', width: W, height: leftH + globeH + regH + 12 }}>
            <div style={{ position: 'absolute', left: 0, top: 0 }}>{left(W, leftH)}</div>
            <Canvas widget={globe} style={{ position: 'absolute', left: 0, top: leftH, width: W, height: globeH }} />
            <Canvas widget={registry} style={{ position: 'absolute', left: 0, top: leftH + globeH, width: W, height: regH }} />
          </div>
        </div>
        {open ? <div style={{ position: 'absolute', left: 0, top: 37, width: W, height: vh }}><PdfPanel note={open} bank={bankObj} onClose={closeNote} scrollHook={scrollHook.current} /></div> : null}
      </>
    } else {
      const cw = W - leftW - rightW
      let pr = { x: 15, y: 15, w: cw - 29, h: H - 37 - 29 }
      if (pr.w > 1600) pr = { x: pr.x + pr.w / 2 - 800, y: pr.y, w: 1600, h: pr.h }
      content = <>
        <div style={{ position: 'absolute', left: 0, top: 37 }}>{left(leftW, H - 37)}</div>
        <div style={{ position: 'absolute', left: leftW, top: 37, width: cw, height: H - 37 }}>
          {!open ? <Canvas widget={globe} style={{ width: '100%', height: '100%' }} /> : (
            <div style={{ position: 'absolute', left: pr.x, top: pr.y, width: pr.w, height: pr.h }}><PdfPanel note={open} bank={bankObj} onClose={closeNote} scrollHook={scrollHook.current} /></div>
          )}
        </div>
        <Canvas widget={registry} style={{ position: 'absolute', left: W - rightW, top: 37, width: rightW, height: H - 37 }} />
      </>
    }
  }
  return (
    <div ref={root} className="nw-page" style={{ background: look.page() }}>
      <Canvas widget={strip} style={{ position: 'absolute', left: 0, top: 0, width: '100%', height: 37 }} />
      {content}
    </div>
  )
}
