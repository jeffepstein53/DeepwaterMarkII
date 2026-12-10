// Economy › Macro (the Qt app's economy::MacroPage): the globe of the 82 economies with the asset registry (G20,
// regions, ☆ WATCH), the cadence filters, and each economy's Asset File (AssetFile.tsx). Painted as the Qt widgets:
// top bar, registry (scaled up to 460 px on large windows), bottom controls. Phones (width < 700): the globe on top at
// full width with finger-sized controls, the registry under it.
// Hooks: DW_MACRO_GROUP (0–6), DW_MACRO_COUNTRY (iso2), DW_MACRO_TAB (0–3), DW_MACRO_DETAIL (inflation|rate|gdp|
// unemployment|confidence), DW_MACRO_SCROLL (px), DW_MACRO_HOVER (x,y page coordinates).
import { useEffect, useMemo, useRef, useState } from 'react'
import '../economy.css'
import { t } from '../../../core/i18n'
import { hook, Ticker, useEvent, useInterval, usePageActive, useRpc, useShownEvent } from '../../../core/page'
import { get, set } from '../../../core/settings'
import { onAccent } from '../../../core/theme'
import { economies, groups, macroSnapshot, macroStatus, toggleWatch, watchlist, macroEnsure, type Economy, type Group, type Ind } from '../../../api/macro'
import { Painted, useSize } from '../../global/Painted'
import { Globe, type GlobeHandle } from './Globe'
import { AssetFile } from './AssetFile'
import { C, display, drawImage, drawIn, drawWrapped, elide, inside, micro, mono, R, rgba, roundRect, width, type Rect } from '../paint'

const GROUPS: Group[] = ['G20', 'America', 'Europe', 'Africa', 'Asia', 'Oceania', 'Watch']

export default function MacroPage() {
  const active = usePageActive()
  // the blinking dots and cursors: one clock for both; the top bar (Ticker) and the registry's title band are painted
  // again, the page is not rendered again twice a second
  const t0 = useRef(performance.now())
  const phaseNow = () => Math.floor((performance.now() - t0.current) / 500)
  const [rev, setRev] = useState(0)
  useShownEvent('macro', () => setRev((r) => r + 1))
  useShownEvent('centralbanks', () => setRev((r) => r + 1))
  useEffect(() => { if (active) macroEnsure().catch(() => {}) }, [active])
  const status = useRpc<Awaited<ReturnType<typeof macroStatus>>>('macro.status', { deep: false }, [rev], 30_000)
  const all = useRpc<Economy[]>('macro.economies', {}, [])
  const groupInfo = useRpc<Awaited<ReturnType<typeof groups>>>('macro.groups', null, [])
  const infl = useRpc<Awaited<ReturnType<typeof macroSnapshot>>>('macro.snapshot', { ind: 'Inflation' as Ind }, [rev])
  const [watch, setWatch] = useState<string[]>([])
  useEffect(() => { watchlist().then(setWatch).catch(() => {}) }, [])
  useEvent<string[]>('macro.watchlist', (w) => setWatch(w))
  const [group, setGroupState] = useState<Group>(() => {
    const h = hook('DW_MACRO_GROUP')
    return GROUPS[Math.max(0, Math.min(6, Number(h ?? get('economy.macro.registryGroup', 0)) || 0))]
  })
  const [list, setList] = useState<Economy[]>([])
  useEffect(() => {
    let live = true // a group picked before this one answers late: dropped
    economies(group).then((l) => { if (live) setList(l) }).catch(() => { if (live) setList([]) })
    return () => { live = false }
  }, [group, watch.join(',')])
  const [filters, setFilters] = useState({ live: true, monthly: true, annual: true })
  const [file, setFile] = useState<string | null>(() => hook('DW_MACRO_COUNTRY')?.toLowerCase() || null)
  const [highlight, setHighlight] = useState<string[]>([])
  const [menu, setMenu] = useState<{ iso: string; x: number; y: number } | null>(null)
  const globe = useRef<GlobeHandle>(null)
  const byIso = useMemo(() => new Map((all.data ?? []).map((e) => [e.iso2, e])), [all.data])
  const inflFreq = useMemo(() => new Map((infl.data ?? []).map((r) => [r.iso2, r.latest.freq])), [infl.data])
  const root = useRef<HTMLDivElement>(null)
  const size = useSize(root)

  const shown = list.filter((e) => {
    if (e.hasPolicyRate) return filters.live
    if (inflFreq.get(e.iso2) === 'M') return filters.monthly
    return filters.annual
  })
  const choose = (g: Group) => { setGroupState(g); set('economy.macro.registryGroup', GROUPS.indexOf(g)) }
  const euroMembers = (iso: string) => (iso === 'ez' ? ['ez', ...(all.data ?? []).filter((e) => e.euroMember).map((e) => e.iso2)] : [iso])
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

  // ---------------------------------------------------------------------------------------------- geometry (resizeEvent)
  const W = size.w, H = Math.max(0, size.h - 36)
  const phone = W > 0 && W < 700
  let globeBox: Rect, regBox: Rect, ctlBox: Rect, k = 1
  if (phone) {
    const gh = Math.max(260, Math.min(Math.floor(W * 0.93), Math.max(260, Math.floor(H / 2))))
    globeBox = R(0, 0, W, gh); ctlBox = R(0, gh - 48, W, 48); regBox = R(0, gh + 2, W, Math.max(0, H - gh - 2))
  } else {
    k = Math.max(1, Math.min(460 / 338, Math.sqrt(W / 1600)))
    const rw = Math.round(338 * k), gw = W - rw
    globeBox = R(0, 0, gw, H); regBox = R(gw + 2, 2, rw - 2, H - 2); ctlBox = R(0, H - 40, gw, 40)
  }

  // ---------------------------------------------------------------------------------------------- top bar
  const paintTop = (g: CanvasRenderingContext2D, w: number, h: number, phase: number) => {
    const on = phase % 2 === 0
    const gr = g.createLinearGradient(0, 0, 0, h); gr.addColorStop(0, C('#150f03')); gr.addColorStop(1, C('#0d0800'))
    g.fillStyle = gr; g.fillRect(0, 0, w, h)
    g.fillStyle = C('#444124'); g.fillRect(0, h - 1, w, 1)
    g.strokeStyle = C('#cdc284'); g.lineWidth = 1.1
    g.beginPath(); g.ellipse(18, 17, 5.5, 5.5, 0, 0, Math.PI * 2); g.stroke()
    g.beginPath(); g.ellipse(18, 17, 2.3, 5.5, 0, 0, Math.PI * 2); g.stroke()
    g.beginPath(); g.moveTo(12.5, 17); g.lineTo(23.5, 17); g.stroke()
    g.fillStyle = on ? C('#f5c518') : C('#736f13'); g.beginPath(); g.ellipse(38, 17, 2.6, 2.6, 0, 0, Math.PI * 2); g.fill()
    const ph = w < 700
    if (!ph) {
      const adv = micro(g, 50, 21, t('economy', 'GLOBAL ASSET NETWORK — LIVE SURVEILLANCE'), C('#5b574e'), 11, 3.5)
      if (phase % 3 !== 2) { g.fillStyle = C('#f5c518'); g.fillRect(50 + adv + 4, 11, 6, 11) }
    }
    const pill = t('economy', '• %1 ECONOMIES · %2 MONTHLY · %3 LIVE FEEDS', cov?.economies ?? 82, cov?.monthly ?? 0, cov?.liveFeeds ?? 0)
    const f = ph ? mono(9, 700, 0.3) : mono(10, 700, 1)
    const pw = ph ? Math.min(width(g, pill, f) + 14, w - 50 - 8) : width(g, pill, f) + 18
    const pr = R(ph ? 50 : w - 15 - pw, 9, pw, 18)
    roundRect(g, pr, 2, C('#4f3f00'), C('#9b8720'))
    drawIn(g, pr, ph ? elide(g, pill, f, pr.w - 8) : pill, f, C('#e7d592'), 'center')
  }

  // ---------------------------------------------------------------------------------------------- registry
  const reg = useRef({ scroll: 0, mouse: [-1, -1] as [number, number], hoverIso: '' })
  const [, regRepaint] = useState(0)
  const lw = regBox.w / k, lh = regBox.h / k
  const rowTop = phone ? 76 : 66, pitch = 31.7
  const labels = GROUPS.map((g) => groupInfo.data?.find((x) => x.group === g)?.label ?? g)
  const tabFont = () => mono(phone ? 10 : 9, 700, phone ? 0.5 : 0.2)
  const tabRects = (g: CanvasRenderingContext2D): Rect[] => {
    const f = tabFont()
    const tw = labels.map((l) => width(g, l, f)), sum = tw.reduce((a, b) => a + b, 0)
    const avail = lw - 12, gap = 2, n = GROUPS.length
    const pad = Math.max(2, Math.min(phone ? 40 : 12, (avail - sum - gap * (n - 1)) / n))
    let x = 6
    return tw.map((w) => { const r = phone ? R(x, 38, w + pad, 30) : R(x, 41, w + pad, 18); x += w + pad + gap; return r })
  }
  const maxScroll = Math.max(0, rowTop + shown.length * pitch - lh + 8)
  if (reg.current.scroll > maxScroll) reg.current.scroll = maxScroll
  const rowAt = (y: number) => {
    if (y < rowTop) return -1
    const i = Math.floor((y - rowTop + reg.current.scroll) / pitch)
    return i >= 0 && i < shown.length ? i : -1
  }
  const badgeFont = mono(9, 700, 0.5)
  const starRect = (g: CanvasRenderingContext2D, row: number): Rect => {
    const y = rowTop + row * pitch - reg.current.scroll
    const bw = width(g, shown[row].badge, badgeFont) + 16
    return R(lw - 8 - bw - 24, y + (pitch - 20) / 2, 20, 20)
  }
  // the registry's title dot and cursor blink: only its title band is painted again (the paint clipped), not the list
  const regHandle = useRef<((r?: Rect) => void) | null>(null)
  const regPhase = useRef(0)
  useInterval(() => {
    const p = phaseNow(), was = regPhase.current
    if (p === was) return
    regPhase.current = p
    if (p % 2 !== was % 2 || (p % 3 === 2) !== (was % 3 === 2)) regHandle.current?.(R(0, 0, regBox.w, 34 * k))
  }, 500)
  const paintReg = (g: CanvasRenderingContext2D) => {
    const phase = regPhase.current, on = phase % 2 === 0
    g.fillStyle = C('#060401'); g.fillRect(0, 0, regBox.w, regBox.h)
    g.save(); g.scale(k, k)
    const [mx, my] = reg.current.mouse
    g.fillStyle = C('#1b1302'); g.fillRect(0, 2, lw, 30)
    g.fillStyle = C('#2a2410'); g.fillRect(0, 32, lw, 1)
    g.fillStyle = on ? C('#6b5f26') : C('#4a421a'); g.beginPath(); g.ellipse(15, 17, 2.5, 2.5, 0, 0, Math.PI * 2); g.fill()
    const adv = micro(g, 28, 21, t('economy', 'ASSET REGISTRY'), C('#605a48'), 11, 3)
    if (phase % 3 !== 2) { g.fillStyle = C('#f5c518'); g.fillRect(28 + adv + 3, 11, 6, 11) }
    drawIn(g, R(0, 2, lw - 12, 30), String(shown.length), mono(11), C('#5c5744'), 'right')
    tabRects(g).forEach((r, i) => {
      const sel = GROUPS[i] === group, hov = inside(r, mx, my)
      if (sel) roundRect(g, r, 2, C('#ffd900'), null)
      drawIn(g, r, labels[i], tabFont(), sel ? onAccent() : hov ? C('#fcd700') : C('#848178'), 'center')
    })
    g.save()
    g.beginPath(); g.rect(0, rowTop, lw, lh - rowTop); g.clip()
    const hover = rowAt(my)
    shown.forEach((e, i) => {
      const y = rowTop + i * pitch - reg.current.scroll
      if (y + pitch < rowTop || y > lh) return
      const live = e.hasPolicyRate, hov = i === hover
      if (live || hov) {
        g.fillStyle = hov ? C('#2a2208') : C('#1e1801'); g.fillRect(0, y, lw, pitch - 1)
        g.fillStyle = hov ? C('#fff09a') : C('#d8c463'); g.fillRect(0, y, 3, pitch - 1)
      }
      const dx = hov ? 5 : 0
      drawIn(g, R(10 + dx, y, 24, pitch), String(i + 1).padStart(2, '0'), mono(11), C('#535037'))
      drawImage(g, e.flag, 33 + dx, y + (pitch - 14) / 2, 21, 14, () => regRepaint((n) => n + 1))
      const nf = display(13, 700, 0.3)
      drawIn(g, R(62 + dx, y, 220, pitch), elide(g, e.displayName.toUpperCase(), nf, lw - 62 - dx - 84), nf, C('#efebdf'))
      const listed = watch.includes(e.iso2)
      if (listed || hov) {
        const sr = starRect(g, i)
        drawIn(g, sr, listed ? '★' : '☆', mono(13, 700), listed ? C('#ffd900') : inside(sr, mx, my) ? C('#fff09a') : C('#6b6346'), 'center')
      }
      const bw = width(g, e.badge, badgeFont) + 16
      const br = R(lw - 8 - bw, y + (pitch - 15) / 2, bw, 15)
      const dim = e.badge === 'WB'
      roundRect(g, br, 2, dim ? C('#1c1805') : C('#544500'), dim ? C('#2a2510') : C('#786504'))
      g.fillStyle = dim ? C('#615e51') : C('#eadf92'); g.beginPath(); g.ellipse(br.x + 5, br.y + br.h / 2, 1.3, 1.3, 0, 0, Math.PI * 2); g.fill()
      drawIn(g, R(br.x + 6, br.y, br.w - 6, br.h), e.badge, badgeFont, dim ? C('#615e51') : C('#eadf92'), 'center')
    })
    if (!shown.length && group === 'Watch')
      drawWrapped(g, R(16, rowTop + 16, lw - 32, 120), t('economy', 'Your watchlist is empty. Add a country with the ☆ of its row in the other tabs, or with a right-click on the globe.'), mono(10), C('#848178'), 'center')
    if (maxScroll > 0) {
      const view = lh - rowTop, th = Math.max(24, (view * view) / (view + maxScroll))
      const ty = rowTop + (view - th) * (reg.current.scroll / maxScroll)
      roundRect(g, R(lw - 3, ty + 2, 2, th - 4), 1, C('#5c5744'), null)
      if (reg.current.scroll < maxScroll - 0.5) {
        const fg = g.createLinearGradient(0, lh - 22, 0, lh); fg.addColorStop(0, rgba(6, 4, 1, 0)); fg.addColorStop(1, C('#060401'))
        g.fillStyle = fg; g.fillRect(0, lh - 22, lw - 4, 22)
      }
    }
    g.restore()
    g.restore()
  }
  const regMove = (x: number, y: number) => {
    reg.current.mouse = [x / k, y / k]
    const r = rowAt(y / k)
    const iso = r >= 0 ? shown[r].iso2 : ''
    if (iso !== reg.current.hoverIso) { reg.current.hoverIso = iso; hoverRow(iso) }
    regRepaint((n) => n + 1)
  }
  // DW_MACRO_HOVER on the registry (page coordinates)
  useEffect(() => {
    const hv = hook('DW_MACRO_HOVER')?.split(',').map(Number)
    if (!hv || hv.length !== 2 || file) return
    const id = window.setTimeout(() => {
      const [px, py] = [hv[0], hv[1] - 36]
      if (inside(regBox, px, py)) regMove(px - regBox.x, py - regBox.y)
    }, Number(hook('DW_MACRO_HOOK_DELAY') ?? 3000))
    return () => clearTimeout(id)
  }, [regBox.x, regBox.w, shown.length])

  // ---------------------------------------------------------------------------------------------- controls
  const ctl = useRef<[number, number]>([-1, -1])
  const [, ctlRepaint] = useState(0)
  const ck = phone ? 1.3 : 1
  const resetRect = () => (phone ? R(8, ctlBox.h - 38, 30, 30) : R(8, ctlBox.h - 31, 22, 22))
  const segRect = (i: number) => {
    const x0 = ctlBox.w - 8 - 230 * ck, xs = [4, 88, 164], ws = [80, 72, 62]
    return phone ? R(x0 + xs[i] * ck, ctlBox.h - 37, ws[i] * ck, 28) : R(x0 + xs[i], ctlBox.h - 29, ws[i], 18)
  }
  const paintCtl = (g: CanvasRenderingContext2D) => {
    const [mx, my] = ctl.current
    const rr = resetRect()
    g.fillStyle = C('#3f3200'); g.fillRect(rr.x, rr.y, rr.w, rr.h)
    g.strokeStyle = inside(rr, mx, my) ? C('#f5c518') : C('#8a7a2a'); g.lineWidth = 1; g.strokeRect(rr.x + 0.5, rr.y + 0.5, rr.w - 1, rr.h - 1)
    const cx = rr.x + rr.w / 2, cy = rr.y + rr.h / 2
    g.strokeStyle = C('#cdc284'); g.lineWidth = 1.2
    g.beginPath(); g.arc(cx, cy, 5, -(40 * Math.PI) / 180, -(320 * Math.PI) / 180, true); g.stroke()
    g.beginPath(); g.moveTo(cx + 3.8, cy - 4.6); g.lineTo(cx + 4.3, cy - 1.6); g.stroke()
    const s0 = segRect(0)
    const frame = R(s0.x - 4, s0.y - 4, 230 * ck, s0.h + 8)
    g.strokeStyle = C('#2a2418'); g.strokeRect(frame.x + 0.5, frame.y + 0.5, frame.w - 1, frame.h - 1)
    const labs = [t('economy', '• LIVE FEED'), t('economy', '• MONTHLY'), t('economy', '• ANNUAL')]
    const st = [filters.live, filters.monthly, filters.annual]
    for (let i = 0; i < 3; ++i) {
      const r = segRect(i)
      let fill = '', border = C('#24211a'), col = C('#3e3c36')
      if (st[i]) {
        if (i === 0) { fill = C('#403300'); border = C('#c9a514'); col = C('#e9dca1') }
        else if (i === 1) { border = C('#7a6614'); col = C('#b1a776') }
        else { border = C('#3a3626'); col = C('#6e6a60') }
      }
      if (fill) { g.fillStyle = fill; g.fillRect(r.x, r.y, r.w, r.h) }
      g.strokeStyle = border; g.strokeRect(r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1)
      g.save(); if (inside(r, mx, my)) g.filter = 'brightness(1.3)'
      drawIn(g, r, labs[i], mono(phone ? 10 : 9, 700, 1), col, 'center')
      g.restore()
    }
  }
  const ctlHit = (x: number, y: number) => inside(resetRect(), x, y) || [0, 1, 2].some((i) => inside(segRect(i), x, y))

  return (
    <div className="eco-page eco-macro" ref={root} onClick={() => menu && setMenu(null)}>
      <div className="eco-topbar-box">
        <Ticker ms={500}>{() => { const phase = phaseNow(); return (
        <Painted box={R(0, 0, W, 36)} paint={(g, w, h) => paintTop(g, w, h, phase)} deps={[phase % 2, phase % 3, cov?.economies, cov?.monthly, cov?.liveFeeds]}
          tip={() => t('economy', 'Economies in the registry · economies with monthly official series · economies with a daily policy-rate feed (central bank or BIS; the euro area counts once)')} />) }}</Ticker>
      </div>
      <div className="eco-stack">
        <div className="eco-globeview" hidden={!!file}>
          <div style={{ position: 'absolute', left: globeBox.x, top: globeBox.y, width: globeBox.w, height: globeBox.h }}>
            <Globe ref={globe} highlight={highlight} tint={tint} nameOf={(iso) => byIso.get(iso)?.displayName ?? null}
              onHover={() => {}} onClick={(iso) => { const e = byIso.get(iso); if (e) setFile(e.iso2) }}
              onContext={(iso, x, y) => { if (byIso.get(iso)) setMenu({ iso, x, y }) }} />
          </div>
          <Painted box={ctlBox} paint={paintCtl} deps={[filters, phone, ctl.current[0], ctl.current[1]]}
            onMove={(x, y) => { ctl.current = [x, y]; ctlRepaint((n) => n + 1) }} onLeave={() => { ctl.current = [-1, -1]; ctlRepaint((n) => n + 1) }}
            cursor={(x, y) => (ctlHit(x, y) ? 'pointer' : 'default')}
            onDown={(x, y) => {
              if (inside(resetRect(), x, y)) { globe.current?.resetView(); setHighlight([]); return }
              const keys = ['live', 'monthly', 'annual'] as const
              for (let i = 0; i < 3; ++i) if (inside(segRect(i), x, y)) { setFilters({ ...filters, [keys[i]]: !filters[keys[i]] }); return }
            }} />
          <Painted box={regBox} paint={paintReg} handle={regHandle} deps={[shown, group, watch, k, phone, labels.join(), reg.current.mouse[0], reg.current.mouse[1], reg.current.scroll]}
            onMove={regMove}
            onLeave={() => { if (hook('DW_MACRO_HOVER')) return; reg.current.mouse = [-1, -1]; if (reg.current.hoverIso) { reg.current.hoverIso = ''; hoverRow('') } regRepaint((n) => n + 1) }}
            onWheel={(_x, _y, dy) => { reg.current.scroll = Math.max(0, Math.min(maxScroll, reg.current.scroll + dy / k)); regRepaint((n) => n + 1); return true }}
            // a finger drags the list (QScroller: kinetic, and a tap still opens the row); the mouse keeps the wheel
            finger={{ get: () => reg.current.scroll * k, max: () => maxScroll * k,
              set: (v) => { reg.current.scroll = Math.max(0, Math.min(maxScroll, v / k)); regRepaint((n) => n + 1) } }}
            cursor={(x, y) => {
              const g = document.createElement('canvas').getContext('2d')!
              return rowAt(y / k) >= 0 || tabRects(g).some((r) => inside(r, x / k, y / k)) ? 'pointer' : 'default'
            }}
            tip={(x, y) => {
              const r = rowAt(y / k)
              if (r < 0) return ''
              const g = document.createElement('canvas').getContext('2d')!
              return inside(starRect(g, r), x / k, y / k) ? (watch.includes(shown[r].iso2) ? t('economy', 'Remove from the watchlist') : t('economy', 'Add to the watchlist')) : ''
            }}
            onDown={(x, y) => {
              const px = x / k, py = y / k
              const g = document.createElement('canvas').getContext('2d')!
              const tr = tabRects(g)
              for (let i = 0; i < tr.length; ++i) if (inside(tr[i], px, py)) { choose(GROUPS[i]); return }
              const r = rowAt(py)
              if (r >= 0 && inside(starRect(g, r), px, py)) { toggleWatch(shown[r].iso2).then(setWatch); return }
              if (r >= 0) setFile(shown[r].iso2)
            }} />
        </div>
        {file && <AssetFile iso={file} onClose={() => { setFile(null); setHighlight([]) }} rev={rev} />}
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
