// What one heatmap cell shows (the Qt app's HeatCells): state word, detail line, fill (hue = meaning, intensity =
// magnitude), text colour, plus the sentence-case value and colour of the signal file. Colours measured on the reference.
import type { TechRead } from '../../../api/analytics'
import { pct, num } from '../../../core/format'
import { M, mix, fixed } from '../kit/qp'
import { tt } from '../kit/mkit'

export const COLUMNS = ['TREND', 'MOMENTUM', 'VOLATILITY', 'VOLUME', 'STRUCTURE', 'LIQUIDITY']
export const columnTitle = (c: number) => tt(COLUMNS[c])
export interface Cell { word: string; detail: string; fill: string | null; text: string; fileValue: string; fileColor: string; fileDetail: string; tip: string }
const fin = (v: number | null | undefined): v is number => v != null && Number.isFinite(v)
export function sortKey(r: TechRead, c: number): number {
  switch (c) {
    case 0: return fin(r.trendPct) ? r.trendPct : -1e9
    case 1: return fin(r.rsi) ? r.rsi : -1e9
    case 2: return fin(r.atrPctile) ? r.atrPctile : -1e9
    case 3: return fin(r.volRatio) ? r.volRatio : -1e9
    case 4: return r.structure === 'Bull' ? 1 : r.structure === 'Bear' ? -1 : 0
    case 5: return !r.liq || r.liq.state === 'None' ? -1e9 : r.liq.closeness
  }
  return 0
}
const cl = (t: number) => Math.max(0, Math.min(1, t))
const mx = (a: string, b: string, t: number) => mix(M(a), M(b), cl(Number.isFinite(t) ? t : 0))
const pct2 = (v: number | null) => pct(v, 2)
const arrowPct = (v: number | null) => ((v ?? 0) >= 0 ? '↑ ' : '↓ ') + pct(v, 2)

export function cell(r: TechRead, c: number): Cell {
  const o: Cell = { word: '', detail: '', fill: null, text: '', fileValue: '', fileColor: '', fileDetail: '', tip: '' }
  const cyan = M('#22d3ee'), red = M('#f87171'), gold = M('#facc15'), grey = M('#a3a09a'), violet = M('#a78bfa')
  switch (c) {
    case 0: {
      o.detail = pct2(r.trendPct); o.fileDetail = o.detail
      o.tip = tt('EMA20 %1 · EMA50 %2\ngap %3 · intensity %4\nNeutral band ±0.10%', num(r.ema20, 4), num(r.ema50, 4), pct2(r.trendPct), fixed(r.trendIntensity, 2))
      const t = r.trendIntensity
      if (r.trend === 'Bull') { o.word = tt('BULLISH'); o.fill = mx('#06292d', '#11909c', Math.pow(t, 0.8) * 1.15); o.text = mx('#6fd3de', '#bff4f8', t); o.fileValue = tt('Bullish'); o.fileColor = cyan }
      else if (r.trend === 'Bear') { o.word = tt('BEARISH'); o.fill = mx('#2f1a12', '#a4544e', Math.pow(t, 0.8) * 1.15); o.text = M('#ffb4ae'); o.fileValue = tt('Bearish'); o.fileColor = red }
      else {
        const pos = !((r.trendPct ?? 0) < 0)
        o.word = tt('NEUTRAL'); o.fill = M(pos ? '#062c2f' : '#2f1a12'); o.text = M(pos ? '#5fc9d4' : '#e9827c'); o.fileValue = tt('Neutral'); o.fileColor = pos ? cyan : red
      }
      break
    }
    case 1: {
      o.detail = fin(r.rsi) ? `RSI ${Math.round(r.rsi)}` : '—'; o.fileDetail = o.detail
      o.tip = tt('RSI(14) %1 · ROC(10) %2\n≥ 70 overbought, ≤ 30 oversold', fixed(r.rsi ?? NaN, 1), pct(r.roc10, 2))
      const rsi = r.rsi ?? NaN
      if (r.momentum === 'Overbought') { o.word = tt('OVERBOUGHT'); o.fill = mx('#6a3431', '#8a4643', (rsi - 70) / 20); o.text = M('#f0a39e'); o.fileValue = tt('Overbought'); o.fileColor = red }
      else if (r.momentum === 'Oversold') { o.word = tt('OVERSOLD'); o.fill = mx('#0a4f53', '#0e6469', (30 - rsi) / 20); o.text = M('#7fd7e2'); o.fileValue = tt('Oversold'); o.fileColor = cyan }
      else {
        o.word = tt('NEUTRAL'); o.fileValue = tt('Neutral')
        if (!(rsi > 50)) { o.fill = mx('#0a3133', '#0d4245', (50 - rsi) / 20); o.text = M('#6fd0db'); o.fileColor = cyan }
        else { o.fill = mx('#3d1f1b', '#63302e', (rsi - 50) / 20); o.text = M('#ec8f88'); o.fileColor = red }
      }
      break
    }
    case 2: {
      o.detail = fin(r.volAnn) ? tt('%1% ann.', num(r.volAnn, 1)) : '—'; o.fileDetail = o.detail
      o.tip = tt('ATR(14) %1% of price, %2th percentile of its last 252 days\n20-day realised volatility %3', fixed(r.atrPct ?? NaN, 2), Math.round(r.atrPctile ?? NaN), o.detail)
      const p = r.atrPctile ?? NaN
      if (r.vol === 'High') { o.word = tt('HIGH'); o.fill = mx('#7a6806', '#9a8306', (p - 80) / 20); o.text = M('#fbe571'); o.fileValue = tt('High'); o.fileColor = gold }
      else if (r.vol === 'Low') { o.word = tt('LOW'); o.fill = mx('#3c4142', '#505556', (20 - p) / 20); o.text = M('#d8d8d8'); o.fileValue = tt('Low'); o.fileColor = grey }
      else {
        o.word = tt('NORMAL'); o.fileValue = tt('Normal')
        if (p > 50) { o.fill = mx('#2a2203', '#3a2f04', (p - 50) / 30); o.text = M('#f4d651'); o.fileColor = gold }
        else { o.fill = M('#2c302f'); o.text = M('#c9c9c9'); o.fileColor = grey }
      }
      break
    }
    case 3: {
      if (r.volume === 'NA') { o.word = tt('N/A'); o.text = M('#73726e'); o.fileValue = tt('N/A'); o.fileColor = grey; o.tip = tt('No usable volume for this instrument or a proxy'); break }
      o.detail = tt('×%1 · %2', num(r.volRatio, 2), r.volTicker); o.fileDetail = o.detail
      o.tip = tt("Last complete day's volume of %1 = ×%2 its 20-day average\n≥ 1.50 above, < 0.75 below", r.volTicker, num(r.volRatio, 2))
      const v = r.volRatio ?? NaN
      if (r.volume === 'Above') { o.word = tt('ABOVE AVG'); o.fill = mx('#8a7608', '#a08a0a', (v - 1.5) / 1); o.text = M('#ffe066'); o.fileValue = tt('Above avg'); o.fileColor = gold }
      else if (r.volume === 'Below') { o.word = tt('BELOW AVG'); o.fill = mx('#363b3c', '#5a5b5b', (0.75 - v) / 0.6); o.text = M('#d0d0d0'); o.fileValue = tt('Below avg'); o.fileColor = grey }
      else {
        o.word = tt('AVERAGE'); o.fileValue = tt('Average')
        if (v > 1) { o.fill = mx('#3a3103', '#4f4304', (v - 1) / 0.5); o.text = M('#f5d64e'); o.fileColor = gold }
        else { o.fill = M('#2f3436'); o.text = M('#c8c8c8'); o.fileColor = grey }
      }
      break
    }
    case 4: {
      o.tip = tt('Last two 5-bar swing highs and lows on daily bars:\nhigher highs + higher lows = bullish, lower + lower = bearish')
      if (r.structure === 'Bull') { o.word = tt('BULLISH'); o.fill = M('#0f747f'); o.text = M('#bdf3f7'); o.fileValue = tt('Bullish'); o.fileColor = cyan }
      else if (r.structure === 'Bear') { o.word = tt('BEARISH'); o.fill = M('#8a4441'); o.text = M('#ffb0aa'); o.fileValue = tt('Bearish'); o.fileColor = red }
      else { o.word = tt('RANGING'); o.text = M('#7d7c76'); o.fileValue = tt('Ranging'); o.fileColor = grey }
      break
    }
    case 5: {
      const l = r.liq
      o.tip = tt('%1 pools on daily bars, %2 untested\nNear = within 1 × ATR(14); recently swept = last 3 days', l?.total ?? 0, l?.untested ?? 0)
      if (!l || l.state === 'None') { o.word = tt('NO POOL'); o.text = M('#73726e'); o.fileValue = tt('No pool'); o.fileColor = grey; break }
      o.detail = arrowPct(l.distPct); o.fileDetail = o.detail
      const k = l.closeness / 100
      if (l.state === 'RecentlySwept') { o.word = tt('RECENTLY SWEPT'); o.fill = M('#897406'); o.text = M('#ffea85'); o.fileValue = tt('Recently swept'); o.fileColor = gold }
      else if (l.state === 'NearPool') { o.word = tt('NEAR POOL'); o.fill = mx('#4f4470', '#665a8c', k); o.text = M('#d6ccf5'); o.fileValue = tt('Near pool'); o.fileColor = violet }
      else if (l.state === 'PoolAbove') { o.word = tt('POOL ABOVE'); o.fill = mx('#221f2c', '#353047', k); o.text = M('#c5bde0'); o.fileValue = tt('Pool above'); o.fileColor = violet }
      else if (l.state === 'PoolBelow') { o.word = tt('POOL BELOW'); o.fill = mx('#211d2d', '#332d48', k); o.text = M('#c5bde0'); o.fileValue = tt('Pool below'); o.fileColor = violet }
      break
    }
  }
  return o
}
