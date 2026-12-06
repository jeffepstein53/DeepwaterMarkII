// Global › Market Hours (the Qt app's hours::MarketHoursPage): the four FX sessions on the user's own clock — analogue
// 24 h dial with session arcs and a radar sweep, 24-hour timeline with today's sessions and overlaps, one card per
// session with its countdown. Everything is computed locally (dw-global sessions.*, tz database). Hooks: DW_TZ, DW_NOW
// (the bridge's env), DW_PAGE_SCROLL.
import { useRef } from 'react'
import '../global.css'
import { t } from '../../../core/i18n'
import { map, useThemeRevision } from '../../../core/theme'
import { useAnimationFrame } from '../../../core/page'
import { Painted } from '../Painted'
import { PageScroll } from '../PageScroll'
import { mono, text, width, cursorBlock, cursorOn, disc, line, ring, compact, elide, rect, pageBackgroundCss, type R } from '../look'
import { offsetLabel } from '../time'
import { useSessionList, useSessionState, useSecond, nowMs, userZone } from '../sessions'
import { paintClock, paintTimeline, paintCard, newClockCaches } from './widgets'

const M = map
const DISCLAIMER = 'FX SESSIONS ARE THE CONVENTIONAL BUSINESS HOURS OF EACH CENTRE, MONDAY TO FRIDAY, DAYLIGHT-SAVING AWARE · SHOWN ON YOUR OWN CLOCK'

interface Layout { clock: R; timeline: R; cards: R[]; disclaimerY: number; height: number; phone: boolean }
// Content layout (content y = page y - 37). Size classes:
//   width ≥ 1300: clock | timeline on top, the four session cards in one row (reference);
//   width < 1300: the cards go 2 x 2 so names, pills and countdowns keep their size.
//   Clock panel 453 px at 1600, 340 px minimum, up to 640 px on big screens (the dial grows with it).
//   Height: 966 = reference. Shorter pages give the band up first, then the panels down to 400 px, then the page scrolls.
//   Taller pages grow the panels and the cards (cards scale uniformly up to 1.25x).
//   phone upright (ui::compact): one column, clock, timeline, the four cards, the disclaimer wrapped; the page scrolls.
function layout(W: number, VH: number): Layout {
  const H = VH + 37
  const m = 14, top = 51 - 37, gap = 11, discH = 30
  if (compact(W)) {
    const w = W - 2 * m
    let y = top
    const clockH = Math.max(420, Math.min(w - 20 + 136, 640))
    const clock = rect(m, y, w, clockH); y += clockH + 10
    const timeline = rect(m, y, w, 370); y += 370 + 10
    const cards: R[] = []
    for (let i = 0; i < 4; i++) { cards.push(rect(m, y, w, 176)); y += 176 + gap }
    return { clock, timeline, cards, disclaimerY: y + 6, height: y + 6 + 50, phone: true }
  }
  const grid = W < 1300
  const cw = grid ? (W - 2 * m - gap + 1) / 2 : (W - 2 * m - 3 * gap + 1) / 4
  const cardScale = Math.max(1, Math.min(Math.min(cw / 385, H / 966), 1.25))
  const cardH = Math.round(176 * cardScale)
  const cardsH = grid ? 2 * cardH + gap : cardH
  const panelH = H <= 966 ? Math.max(400, Math.min(566, H - 51 - 10 - cardsH - discH + 1)) : Math.max(566, 566 + Math.floor((H - 966) * 0.8) - (cardH - 176))
  const clockW = W < 1400 ? Math.max(340, Math.floor(W * 0.3)) : W <= 1600 ? 453 : Math.min(640, 453 + Math.floor((W - 1600) / 5))
  const clock = rect(m, top, clockW, panelH)
  const timeline = rect(m + clockW + 10, top, W - 2 * m - clockW - 10 + 1, panelH)
  const cardsTop = top + panelH + 10
  const cards: R[] = []
  for (let i = 0; i < 4; i++) {
    const col = grid ? i % 2 : i, row = grid ? Math.floor(i / 2) : 0
    const x0 = m + Math.round(col * (cw + gap)), x1 = m + Math.round(col * (cw + gap) + cw)
    cards.push(rect(x0, cardsTop + row * (cardH + gap), x1 - x0, cardH))
  }
  return { clock, timeline, cards, disclaimerY: cardsTop + cardsH + 17, height: cardsTop + cardsH + discH, phone: false }
}

export default function MarketHoursPage() {
  const rev = useThemeRevision()
  const { list, ready } = useSessionList()
  const { state, day } = useSessionState(ready, true)
  const now = useSecond()
  const zone = userZone()
  const clockRef = useRef<(() => void) | null>(null)
  const stripRef = useRef<(() => void) | null>(null)
  const timelineRef = useRef<(() => void) | null>(null)
  const caches = useRef(newClockCaches())
  const t0 = useRef(performance.now())
  // the sweep at 20 fps; the strip's cursor blinks on the same frames
  const lastBlink = useRef(cursorOn())
  useAnimationFrame(() => {
    clockRef.current?.()
    const b = cursorOn()
    if (b !== lastBlink.current) { lastBlink.current = b; stripRef.current?.() }
  }, 20, ready)
  const live = state?.live ?? 0
  const minute = Math.floor(now / 60000)

  const paintStrip = (g: CanvasRenderingContext2D, w: number) => {
    const lg = g.createLinearGradient(0, 0, w, 0)
    lg.addColorStop(0, M('#1a1003')); lg.addColorStop(0.5, M('#120b04')); lg.addColorStop(1, M('#161004'))
    g.fillStyle = lg; g.fillRect(0, 0, w, 36)
    g.fillStyle = M('#4b3e21'); g.fillRect(0, 36, w, 1)
    ring(g, 18.5, 18, 4.8, M('#8a7a3a'), 1.1)
    line(g, 18.5, 18, 18.5, 15, M('#8a7a3a'), 1.1); line(g, 18.5, 18, 20.7, 18.8, M('#8a7a3a'), 1.1)
    disc(g, 40.5, 18, 4, M('rgba(252,215,0,0.235)')); disc(g, 40.5, 18, 2.5, M('#c9a90c'))
    const bf = mono(9, 700, 1)
    const bt = t('global', '%1/4 SESSIONS LIVE · YOUR CLOCK %2', live, offsetLabel(nowMs(), zone))
    const bw = Math.floor(width(g, '• ' + t('global', '%1/4 SESSIONS LIVE · YOUR CLOCK %2', 0, offsetLabel(nowMs(), zone)), bf)) + 12
    const br = rect(w - 14 - bw, 9, bw, 18)
    const tf = mono(10, 400, 2.4)
    if (!compact(w) || br.x - 12 - 50 >= 120) {
      const title = t('global', 'MARKET HOURS — THE FOUR FX SESSIONS')
      const tw = text(g, 50, 21.5, compact(w) ? elide(g, title, tf, br.x - 12 - 50) : title, tf, M('#6d6a61'))
      if (cursorOn()) cursorBlock(g, 50 + tw, 12.5)
    }
    g.beginPath(); g.roundRect?.(br.x + 0.5, br.y + 0.5, br.w - 1, br.h - 1, 2)
    g.fillStyle = M('#1e1803'); g.fill(); g.strokeStyle = M('#8a7e45'); g.lineWidth = 1; g.stroke()
    disc(g, br.x + 8, br.y + br.h / 2 + 0.5, 1.6, M('#fcd700'))
    text(g, br.x + 14, br.y + br.h / 2 + 4, bt, bf, M('#fff2b0'))
  }

  return (
    <div className="gl-page" style={{ background: M('#040201') }}>
      <PageScroll top={37} contentHeight={(w, vh) => layout(w, vh).height} contentStyle={pageBackgroundCss()}>
        {(w, vh) => {
          const L = layout(w, vh)
          return <>
            <Painted box={L.clock} handle={clockRef} deps={[state, list, zone, rev]}
              paint={(g, cw, ch) => paintClock(g, cw, ch, caches.current, nowMs(), zone, list, state, performance.now() - t0.current)} />
            <Painted box={L.timeline} handle={timelineRef} deps={[minute, state, day, list, zone, rev]}
              paint={(g, cw, ch) => paintTimeline(g, cw, ch, nowMs(), zone, list, day, () => timelineRef.current?.())} />
            {list.map((s, i) => L.cards[i] ? <Painted key={s.id} box={L.cards[i]} deps={[now, state, rev]}
              paint={(g, cw, ch) => paintCard(g, cw, ch, s, state?.sessions[i], nowMs(), () => {})} /> : null)}
            <div className={`gl-disclaimer${L.phone ? ' wrap' : ''}`} style={{ left: 14, top: L.disclaimerY - 8, width: L.phone ? w - 28 : undefined, color: M('#65655c') }}>
              {t('global', DISCLAIMER)}
            </div>
          </>
        }}
      </PageScroll>
      <Painted box={rect(0, 0, 4000, 37)} handle={stripRef} deps={[live, minute, rev, ready]} style={{ width: '100%' }}
        paint={(g, w) => paintStrip(g, w)} />
    </div>
  )
}

// ------------------------------------------------------------------------------------------------ widgets
// The page's three parts alone in a box (ui/widgets: custom tabs): the dial, the timeline, the four session cards.
/** The 24 h dial with the session arcs and its radar sweep (20 fps). */
export function SessionClockWidget({ w, h }: { w: number; h: number }) {
  const rev = useThemeRevision()
  const { list, ready } = useSessionList()
  const { state } = useSessionState(ready, true)
  const zone = userZone()
  const ref = useRef<(() => void) | null>(null)
  const caches = useRef(newClockCaches())
  const t0 = useRef(performance.now())
  useAnimationFrame(() => ref.current?.(), 20, ready)
  return <Painted box={rect(0, 0, w, h)} handle={ref} deps={[state, list, zone, rev]}
    paint={(g, cw, ch) => paintClock(g, cw, ch, caches.current, nowMs(), zone, list, state, performance.now() - t0.current)} />
}
/** The 24-hour timeline: today's sessions and their overlaps. */
export function SessionTimelineWidget({ w, h }: { w: number; h: number }) {
  const rev = useThemeRevision()
  const { list, ready } = useSessionList()
  const { state, day } = useSessionState(ready, true)
  const now = useSecond()
  const zone = userZone()
  const ref = useRef<(() => void) | null>(null)
  const minute = Math.floor(now / 60000)
  return <Painted box={rect(0, 0, w, h)} handle={ref} deps={[minute, state, day, list, zone, rev]}
    paint={(g, cw, ch) => paintTimeline(g, cw, ch, nowMs(), zone, list, day, () => ref.current?.())} />
}
/** The four session cards with their countdowns: one row, 2 × 2 or one column as the box allows. */
export function SessionCardsWidget({ w, h }: { w: number; h: number }) {
  const rev = useThemeRevision()
  const { list, ready } = useSessionList()
  const { state } = useSessionState(ready, true)
  const now = useSecond()
  const gap = 8
  const cols = w >= 4 * 300 ? 4 : w >= 2 * 280 ? 2 : 1
  const rows = Math.ceil(4 / cols)
  const cw = (w - (cols - 1) * gap) / cols, ch = Math.max(60, (h - (rows - 1) * gap) / rows)
  return <>{list.map((s, i) => {
    const r = rect(Math.round((i % cols) * (cw + gap)), Math.round(Math.floor(i / cols) * (ch + gap)), Math.round(cw), Math.round(ch))
    return <Painted key={s.id} box={r} deps={[now, state, rev, r.w, r.h]} paint={(g, pw, ph) => paintCard(g, pw, ph, s, state?.sessions[i], nowMs(), () => {})} />
  })}</>
}
