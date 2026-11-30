// CENTRAL BANKS panel (the Qt app's overview::CentralBanksPanel) and ASSET REGISTRY panel (overview::RegistryPanel).
import { t } from '../../../core/i18n'
import { map, onAccent } from '../../../core/theme'
import { num, dash } from '../../../core/format'
import { flagImage } from '../../../kit'
import * as L from '../look'
import { mono, sans, display, text, textRight, textCenter, width, rect, measureCtx, type R } from '../look'
import { fmtDay } from '../time'

const M = map
const ok = (v: number | null | undefined): v is number => v != null && Number.isFinite(v)

// ================================================================================================ central banks
export interface BankRow { name: string; currency: string; flag: string; rate: number | null; nextMeeting: string | null; cut: number | null; hold: number | null; hike: number | null; oddsSource: string; rateSource: string }
export interface Banks { rows: BankRow[]; status: string }
/** The eight banks of the majors: names only until the rates service answers. */
export function initialBanks(): Banks {
  const b = [['Fed', 'USD', 'us'], ['ECB', 'EUR', 'eu'], ['BoE', 'GBP', 'gb'], ['BoJ', 'JPY', 'jp'], ['RBA', 'AUD', 'au'], ['RBNZ', 'NZD', 'nz'], ['BoC', 'CAD', 'ca'], ['SNB', 'CHF', 'ch']]
  return { rows: b.map(([name, currency, flag]) => ({ name, currency, flag, rate: null, nextMeeting: null, cut: null, hold: null, hike: null, oddsSource: '', rateSource: '' })), status: t('global', 'CONNECTING…') }
}
const pitchOf = (H: number, n: number) => Math.min(24.4 + Math.max(0, H - 262) / 8, (H - 88) / Math.max(1, n - 1))
export function banksTip(b: Banks, W: number, H: number, x: number, y: number): string {
  const pitch = pitchOf(H, b.rows.length)
  const i = Math.floor((y - 74 + pitch / 2) / pitch)
  if (i < 0 || i >= b.rows.length || y <= 62) return ''
  const r = b.rows[i]
  if (x >= W - 190) return r.oddsSource
  if (x >= (W < 700 ? 140 : 180) && x < (W < 700 ? 232 : 290)) return r.rateSource
  return ''
}
export function paintBanks(g: CanvasRenderingContext2D, W: number, H: number, b: Banks, repaint: () => void) {
  L.panel(g, rect(0, 0, W, H), '#0d0802')
  L.panelTitle(g, rect(0, 0, W, H), t('global', 'CENTRAL BANKS'))
  if (b.status) textRight(g, W - 14, 21, b.status.toUpperCase(), mono(9, 400, 2), M('#5e5b50'))
  const hf = mono(9, 400, 0.8), hy = 53
  const narrow = W < 700, phone = W < 520
  const xRate = phone ? 176 : narrow ? 212 : 267, xNext = phone ? 190 : narrow ? 240 : 329, xCut = W - 139, xHold = W - 74, xHike = W - 11
  const hc = M('#66635b')
  text(g, 11, hy, t('global', 'CENTRAL BANK'), hf, hc)
  textRight(g, xRate - 14, hy, t('global', 'RATE'), hf, hc)
  if (!phone) text(g, xNext, hy, t('global', 'NEXT MEETING'), hf, hc)
  textRight(g, xCut, hy, t('global', 'CUT'), hf, hc)
  textRight(g, xHold, hy, t('global', 'HOLD'), hf, hc)
  textRight(g, xHike, hy, t('global', 'HIKE'), hf, hc)
  const pitch = pitchOf(H, b.rows.length)
  const nf = sans(12), vf = mono(12), bf = mono(12, 700)
  g.fillStyle = M('#181408'); g.fillRect(1, 33, W - 2, 1)
  g.fillStyle = M('#16120a')
  b.rows.forEach((_, i) => g.fillRect(11, Math.round(74 + i * pitch - pitch / 2), W - 22, 1))
  const dashC = M('#4c4a44')
  b.rows.forEach((r, i) => {
    const cy = 74 + i * pitch, base = cy + 4.5
    const im = flagImage(r.flag, repaint)
    if (im.complete && im.naturalWidth) g.drawImage(im, 11, cy - 6, 18, 12)
    const w = text(g, 35, base, r.name, nf, M('#e7e6e1'))
    text(g, 35 + w + 2, base, '(' + r.currency + ')', nf, M('#73706a'))
    textRight(g, xRate, base, ok(r.rate) ? num(r.rate, 2) + '%' : dash(), bf, ok(r.rate) ? M('#fffffc') : dashC)
    text(g, xNext, base, r.nextMeeting ? fmtDay(r.nextMeeting, phone ? 'dd MMM' : 'dd MMM yyyy') : dash(), vf, r.nextMeeting ? M('#f5f2ed') : dashC)
    const prob = (v: number | null) => (ok(v) ? num(v, 0) + '%' : dash())
    const cu = ok(r.cut) ? r.cut : -1, ho = ok(r.hold) ? r.hold : -1, hi = ok(r.hike) ? r.hike : -1
    const hikeMax = ok(r.hike) && hi > ho && hi >= cu
    const cutMax = ok(r.cut) && !hikeMax && cu > ho && cu > hi
    const holdMax = ok(r.hold) && !hikeMax && !cutMax
    textRight(g, xCut, base, prob(r.cut), cutMax ? bf : vf, !ok(r.cut) ? dashC : cutMax ? M('#e0666b') : M('#7e6261'))
    textRight(g, xHold, base, prob(r.hold), holdMax ? bf : vf, !ok(r.hold) ? dashC : holdMax ? M('#fffffa') : M('#adaaa4'))
    textRight(g, xHike, base, prob(r.hike), hikeMax ? bf : vf, !ok(r.hike) ? dashC : hikeMax ? M('#65cfe0') : M('#4f7e81'))
  })
}

// ================================================================================================ asset registry
export interface RegistryRow { iso2: string; name: string; institution: string; primary: boolean; bankName: string; flag: string }
export interface Registry { tabs: RegistryRow[][]; status: string }
export const REGIONS = ['G20', 'AMERICA', 'EUROPE', 'AFRICA', 'ASIA', 'OCEANIA', 'WATCH']   // settings values
const regionLabel = (i: number) => t('global', ['★ G20', 'AMERICA', 'EUROPE', 'AFRICA', 'ASIA', 'OCEANIA', '☆ WATCH'][i])
const PITCH = 31.7

export class RegistryGeo {
  W = 0; H = 0; tab = 0; scroll = 0
  reg: Registry = { tabs: [], status: t('global', 'CONNECTING…') }
  rows(): RegistryRow[] { return this.reg.tabs[this.tab] ?? [] }
  cursorRect(): R { const x = 30 + width(measureCtx(), t('global', 'ASSET REGISTRY'), mono(10, 400, 2.2)); return rect(Math.floor(x), 10, 9, 14) }
  tabRects(): R[] {
    const g = measureCtx(), f = mono(10, 400, 1)
    let sum = 0
    for (let i = 0; i < REGIONS.length; i++) sum += width(g, regionLabel(i), f)
    const pad = Math.max(2, Math.min((this.W - 12 - sum - 2 * (REGIONS.length - 1)) / REGIONS.length, 8))
    const out: R[] = []
    let x = 6
    for (let i = 0; i < REGIONS.length; i++) { const w = width(g, regionLabel(i), f) + pad; out.push(rect(x, 38, w, 18)); x += w + 2 }
    return out
  }
  rowAt(y: number): number {
    if (y <= 63) return -1
    const k = Math.floor((y - 63 + this.scroll) / PITCH)
    return k >= 0 && k < this.rows().length ? k : -1
  }
  starRect(k: number): R {
    const badge = '• ' + this.rows()[k].institution.toUpperCase()
    const bw = width(measureCtx(), badge, mono(9, 700)) + 10
    const cy = 63 + k * PITCH - this.scroll + PITCH / 2
    return rect(this.W - 12 - bw - 6 - 26, cy - 10, 20, 20)
  }
  clampScroll() { this.scroll = Math.max(0, Math.min(this.scroll, Math.max(0, this.rows().length * PITCH - (this.H - 64)))) }
}
const flagImgs = new Map<string, HTMLImageElement>()
function flagByUrl(url: string, onLoad: () => void): HTMLImageElement {
  let i = flagImgs.get(url)
  if (!i) { i = new Image(); i.src = url; flagImgs.set(url, i) }
  if (!i.complete) i.addEventListener('load', onLoad, { once: true })
  return i
}

export function paintRegistry(g: CanvasRenderingContext2D, geo: RegistryGeo, watch: Set<string>, hoverTab: number, hoverRow: number, mouse: { x: number; y: number } | null, blinkOn: boolean, repaint: () => void) {
  const W = geo.W, H = geo.H
  g.fillStyle = M('#0a0802'); g.fillRect(0, 0, W, H)
  const hb = g.createLinearGradient(0, 0, 0, 64)
  hb.addColorStop(0, M('#231e06')); hb.addColorStop(1, M('#120d02'))
  g.fillStyle = hb; g.fillRect(0, 0, W, 64)
  g.strokeStyle = M('#433d2c'); g.lineWidth = 1; g.strokeRect(0.5, 0.5, W - 1, H - 1)
  L.brackets(g, rect(0, 0, W, H))
  L.disc(g, 17.5, 17, 2.5, M('#6b5f26'))
  text(g, 30, 20.5, t('global', 'ASSET REGISTRY'), mono(10, 400, 2.2), M('#75705f'))
  if (blinkOn) { const c = geo.cursorRect(); L.cursorBlock(g, c.x + 1, 11, 6, 12) }
  const idx = geo.rows()
  textRight(g, W - 15, 20.5, geo.reg.tabs.length ? String(idx.length) : dash(), mono(10), M('#645c46'))
  const tr = geo.tabRects()
  const tf = mono(10, 400, 1), tfb = mono(10, 700, 1)
  tr.forEach((r, i) => {
    if (i === geo.tab) L.fillRound(g, r.x, r.y, r.w, r.h, 3, M('#fcd700'))
    text(g, r.x + 4, r.y + r.h / 2 + 3.5, regionLabel(i), i === geo.tab || i === hoverTab ? tfb : tf,
      i === geo.tab ? onAccent() : i === hoverTab ? M('#fcd700') : M('#98948a'))
  })
  const lr = rect(0, 63, W, H - 63 - 1)
  g.save()
  g.beginPath(); g.rect(lr.x, lr.y, lr.w, lr.h); g.clip()
  g.fillStyle = M('#6b6045'); g.fillRect(0, lr.y, 2, lr.h)
  if (!idx.length) {
    if (geo.tab === 6 && geo.reg.tabs.length) {
      const f = mono(10)
      const lines = L.layoutLines(g, t('global', 'Your watchlist is empty. Add a country with the ☆ of its row in the other tabs.'), f, W - 32)
      const a = L.ascent(g, f)
      lines.forEach((l, i) => textCenter(g, W / 2, lr.y + 20 + a + i * (f.px * 1.32), l, f, M('#848178')))
    } else
      textCenter(g, W / 2, lr.y + 60, !geo.reg.tabs.length ? (geo.reg.status ? geo.reg.status.toUpperCase() : t('global', 'NO DATA')) : t('global', 'NO COUNTRY'), mono(10, 400, 2.5), M('#4c4e4e'))
  }
  const xf = mono(11), nf = display(13, 700, 0.8), bf = mono(9, 700)
  for (let k = 0; k < idx.length; k++) {
    const r = idx[k]
    const top = lr.y + k * PITCH - geo.scroll, cy = top + PITCH / 2
    if (top > lr.y + lr.h) break
    if (top + PITCH < lr.y) continue
    const rg = g.createLinearGradient(2, 0, W, 0)
    if (r.primary) { rg.addColorStop(0, M('#201901')); rg.addColorStop(1, M('#2f2604')) }
    else { rg.addColorStop(0, M('#030201')); rg.addColorStop(1, M('#140f03')) }
    g.fillStyle = rg; g.fillRect(2, top, W - 3, PITCH)
    if (r.primary) { g.fillStyle = M('#fae77c'); g.fillRect(0, top, 2, PITCH) }
    text(g, 12, cy + 4, String(k + 1).padStart(2, '0'), xf, M('#615c45'))
    const im = r.flag ? flagByUrl(r.flag, repaint) : flagImage(r.iso2, repaint)
    if (im.complete && im.naturalWidth) g.drawImage(im, 33, cy - 7.5, 22, 15)
    text(g, 63, cy + 4.5, r.name.toUpperCase(), nf, M('#fffff1'))
    const badge = '• ' + r.institution.toUpperCase()
    const bw = width(g, badge, bf) + 10
    const br = rect(W - 12 - bw - 6, cy - 9, bw + 6, 18)
    L.boxRound(g, br.x, br.y, br.w, br.h, 2, r.primary ? M('#594c01') : M('#141002'), r.primary ? M('#8a7a2a') : M('#2a2614'))
    text(g, br.x + 8, br.y + br.h / 2 + 3.5, badge, bf, r.primary ? M('#fbebaa') : M('#4e4b40'))
    const listed = watch.has(r.iso2)
    if (listed || k === hoverRow) {
      const sr = geo.starRect(k)
      L.textIn(g, sr.x, sr.y, sr.w, sr.h, listed ? '★' : '☆', mono(13, 700), listed ? M('#fcd700') : mouse && L.inR(sr, mouse.x, mouse.y) ? M('#fff09a') : M('#6b6346'), 'center')
    }
    g.fillStyle = M('#1e1a0f'); g.fillRect(2, top + PITCH - 1, W - 3, 1)
  }
  g.restore()
  L.brackets(g, rect(0, 0, W, H))
}
