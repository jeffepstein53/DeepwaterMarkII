// Global › Overview (the Qt app's overview::OverviewPage + OverviewData): the command post. Market tape with session
// clocks, Squawk wire (EN/FR), Risk Sentiment, Currency Strength, Central Banks, rotating globe and Asset Registry: the
// panels are widgets (./widgets.tsx, also placed on custom tabs), laid out here as the Qt page.
// Hooks: DW_STRENGTH_HOVER=x,y (crosshair at panel coords), DW_STRENGTH_ZOOM=n (wheel steps, + = in), DW_PAGE_SCROLL;
// shot.mjs --hover / --click play DW_OVERVIEW_HOVER / DW_OVERVIEW_CLICK.
import { useRef, type ReactNode } from 'react'
import '../global.css'
import { useSize } from '../Painted'
import { PageScroll } from '../PageScroll'
import { InView } from '../../../core/page'
import { t } from '../../../core/i18n'
import { rect, compact, pageBackgroundCss, type R } from '../look'
import { TapeWidget, SquawkWidget, RiskWidget, StrengthWidget, BanksWidget, GlobeWidget, RegistryWidget } from './widgets'

interface Layout { squawk: R; risk: R; strength: R; banks: R; globe: R; registry: R; height: number }
// Layout of the panels for a content width W and visible height VH (content coordinates start 42 px under the page
// top, so y = reference y - 42). Returns the content height; the page scrolls when it exceeds VH.
//   ≥ 1340 wide: the reference's three columns; side columns 408 px at 1600, wider on big screens (≤ 760), narrower
//     down to 340 on laptops.  < 1340 wide: two columns and, below them, the globe and the Asset Registry side by side.
//   Heights: at the reference height (966) exactly the reference; taller pages give the extra height mostly to the
//   Currency Strength chart and the globe; shorter ones shrink down to usable minimums, then scroll.
//   phone upright (ui::compact): one column, every panel the full width at a fixed height, the page scrolls.
function layout(W: number, VH: number): Layout {
  const m = 8, g = 7, top = 7
  if (compact(W)) {
    const w = W - 2 * m
    let y = top
    const put = (h: number) => { const r = rect(m, y, w, h); y += h + g; return r }
    const squawk = put(Math.max(420, Math.min(VH - 40, 620))), risk = put(470), strength = put(420), banks = put(300)
    const globe = put(Math.max(260, Math.min(Math.floor((w * 3) / 4), 420))), registry = put(420)
    return { squawk, risk, strength, banks, globe, registry, height: y }
  }
  const H = VH + 42
  const extra = Math.max(0, H - 966), short = Math.max(0, 966 - H)
  const riskH = 245 + Math.floor(extra * 0.15) - Math.min(45, Math.floor(short * 0.25))
  const cbH = 262 + Math.floor(extra * 0.1) - Math.min(40, Math.floor(short * 0.2))
  const minStrength = 270
  const colH = Math.max(H - 42 - top - 7, riskH + 6 + minStrength + g + cbH)
  const bottom = top + colH
  const three = W >= 1340
  let side: number, midX: number, midW: number
  if (three) {
    side = W <= 1600 ? Math.max(340, Math.min(408 - Math.trunc(((1600 - W) * 3) / 10), 408)) : Math.min(760, 408 + Math.trunc(((W - 1600) * 3) / 10))
    midX = m + side + g
    midW = W - 2 * m - 2 * side - 2 * g
  } else {
    side = Math.max(330, Math.min(Math.floor(W * 0.35), 420))
    midX = m + side + g
    midW = W - m - midX
  }
  const squawk = rect(m, top, side, bottom - top)
  let risk: R, strength: R, banks: R
  if (midW >= 1700) {
    const rowH = Math.max(riskH, cbH), riskW = Math.floor(midW * 0.55)
    risk = rect(midX, top, riskW, rowH)
    banks = rect(midX + riskW + g, top, midW - riskW - g, rowH)
    strength = rect(midX, top + rowH + 6, midW, bottom - (top + rowH + 6))
  } else {
    risk = rect(midX, top, midW, riskH)
    strength = rect(midX, top + riskH + 6, midW, bottom - cbH - g - (top + riskH + 6) + 1)
    banks = rect(midX, bottom - cbH, midW, cbH)
  }
  if (three) {
    const mapH = Math.max(250, 365 + Math.floor(extra * 0.35) - Math.min(115, Math.floor(short * 0.5)))
    const globe = rect(W - m - side, top, side, mapH)
    const registry = rect(W - m - side, top + mapH + 6, side, bottom - (top + mapH + 6))
    return { squawk, risk, strength, banks, globe, registry, height: bottom + 7 }
  }
  const rowTop = bottom + g, rowH = 400
  const globeW = Math.max(320, Math.min(Math.floor((W - 2 * m) * 0.42), 520))
  return { squawk, risk, strength, banks, globe: rect(m, rowTop, globeW, rowH), registry: rect(m + globeW + g, rowTop, W - 2 * m - globeW - g, rowH), height: rowTop + rowH + 7 }
}

// ------------------------------------------------------------------------------------------------ page
/** A widget at its place on the page; `zone`: its name for the screen capture (shell/zones.ts), `label` its title. */
function Place({ r, zone, label, children }: { r: R; zone?: string; label?: string; children: ReactNode }) {
  return <div data-zone={zone} data-zone-label={label} style={{ position: 'absolute', left: r.x, top: r.y, width: r.w, height: r.h }}><InView>{children}</InView></div>
}

export default function OverviewPage() {
  const pageRef = useRef<HTMLDivElement>(null)
  const page = useSize(pageRef)
  const tape = rect(7, 7, Math.max(0, page.w - 14), 35)
  return (
    <div ref={pageRef} className="gl-page" style={pageBackgroundCss()}>
      <Place r={tape}><TapeWidget w={tape.w} h={tape.h} /></Place>
      <PageScroll top={42} contentHeight={(w, vh) => layout(w, vh).height} contentStyle={pageBackgroundCss()}>
        {(w, vh) => {
          const Lo = layout(w, vh)
          return <>
            <Place r={Lo.squawk} zone="overview.squawk" label="SQUAWK"><SquawkWidget w={Lo.squawk.w} h={Lo.squawk.h} /></Place>
            <Place r={Lo.risk} zone="overview.risk" label={t('global', 'RISK SENTIMENT')}><RiskWidget w={Lo.risk.w} h={Lo.risk.h} /></Place>
            <Place r={Lo.strength} zone="overview.strength" label={t('global', 'CURRENCY STRENGTH')}><StrengthWidget w={Lo.strength.w} h={Lo.strength.h} /></Place>
            <Place r={Lo.banks} zone="overview.banks" label={t('global', 'CENTRAL BANKS')}><BanksWidget w={Lo.banks.w} h={Lo.banks.h} /></Place>
            <Place r={Lo.globe} zone="overview.globe" label={t('global', 'GLOBAL MAP')}><GlobeWidget w={Lo.globe.w} h={Lo.globe.h} /></Place>
            <Place r={Lo.registry} zone="overview.registry" label={t('global', 'ASSET REGISTRY')}><RegistryWidget w={Lo.registry.w} h={Lo.registry.h} /></Place>
          </>
        }}
      </PageScroll>
    </div>
  )
}
