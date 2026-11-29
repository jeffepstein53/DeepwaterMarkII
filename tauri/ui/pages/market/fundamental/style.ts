// Colours measured on the Fundamental Heatmap reference frames (the Qt app's FundStyle), mapped onto the current theme.
import { t } from '../../../core/i18n'
import { isDefault, isDark, roles } from '../../../core/theme'
import { M, alpha, mono as qmono, sans as qsans, cond, type F } from '../kit/qp'
import type { Shade } from '../../../api/fundamental'

const BASE = {
  page: '#040302', strip: '#120d04', stripRule: '#443b24', stripText: '#5a574d', gold: '#f2d900', goldDot: '#c9bf38', badgeBorder: '#6c6229', badgeBg: '#1a1503', badgeText: '#e8c84a',
  card: '#0c0601', cardBorder: '#3e381d', panelBorder: '#413b27', bracket: '#8a7d60', diamond: '#d4b020',
  label: '#5a564e', label2: '#7d7f6a', dim: '#4a463e', sub: '#8a877e', white: '#fffdf1', text: '#e8e6e0', body: '#c8c4bc',
  cyan: '#40d0e3', cyanText: '#4fd0dc', cyanScore: '#329ca1', red: '#ea837e', redScore: '#f08784',
  accentCyan: '#73cad1', accentNeutral: '#dfdfdb', accentRed: '#e39a8d',
  pillBull: '#144e54', pillBullBorder: '#1d5557', pillNeutral: '#292825', pillNeutralText: '#cdcdcd', pillBear: '#552924', pillBearText: '#c16762',
  selGold: '#bbad7c', selIdle: '#6a6b66', track: '#1b1b0f',
  hikeA: '#148996', hikeB: '#26c4d5', hikeText: '#c8f4f8', holdBg: '#2a2826', holdText: '#e0ddd6', cutA: '#8a3a30', cutB: '#c8584c', cutText: '#fbe0dc', meetBorder: '#1a150a', meetGold: '#f0d040',
  gaugeTeal: '#0e4b4b', gaugeOlive: '#4f4a0b', gaugeBrown: '#663b2d', gaugeRed: '#6c3c36', gaugeLabel: '#4a463e', headline: '#fcda0b', legendGold: '#eed75d',
  segActive: '#ffe611',
  chartBg: '#060502', chartBorder: '#14120b', chartTitle: '#5a564e', chartSub: '#3f3d36', axis: '#6f6c63', grid: '#110f08', zero: '#2a2618', policyLine: '#3cc3d4',
  policyValue: '#83cedb', policyFill: '#0b2120', inflLine: '#efd66e', inflAbove: '#3f1e14', inflBelow: '#0b2120', target: '#d0d0c8', inflRed: '#e06050', inflGold: '#f0c840',
  tipBg: '#0d0601', tipBorder: '#5d4b2a', tipDate: '#8a857c', tipCyan: '#2ec8d0', crosshair: '#c8c4bc',
  readBg: '#151004', readBorder: '#2a2010', readRule: '#3a3020', badgeGoldBg: '#533c00', badgeGold: '#f0c040',
  tabActiveBg: '#332901', tabActive: '#f2e6b3', baseCode: '#f2d060', rowRule: '#1d180d', better: '#20c8dc', verdictBg: '#0a1512', verdictBorder: '#364d44', verdictLabel: '#4a5a52',
  verdictCyan: '#3ad0e0', verdictNeutral: '#e8e6e0',
  cellCurrency: '#0f0a02', cellSelected: '#362d05', cellSelBorder: '#938243', rowSelBorder: '#c8a840', scoreDim: '#4e4428', biasHeader: '#f0c840',
}
export type Colors = typeof BASE
export function col(): Colors {
  if (isDefault()) return BASE
  const o = {} as Colors
  for (const k of Object.keys(BASE) as (keyof Colors)[]) o[k] = M(BASE[k])
  return o
}
export interface CellLook { fill: string; border: string; word: string; sub: string }
export function look(s: Shade): CellLook {
  const l: CellLook = s === 'StrongPos' ? { fill: M('#1b8a95'), border: M('#4fa7a4'), word: M('#9cecf4'), sub: M('#5ccad6') }
    : s === 'WeakPos' ? { fill: M('#0f525a'), border: M('#226a6e'), word: M('#7fd6df'), sub: M('#4aa8b2') }
    : s === 'Neutral' ? { fill: M('#282724'), border: M('#3a3934'), word: M('#e8e6e0'), sub: M('#a8a59e') }
    : s === 'WeakNeg' ? { fill: M('#5e2d27'), border: M('#7a423a'), word: M('#f08070'), sub: M('#c86a5e') }
    : s === 'StrongNeg' ? { fill: M('#8a453c'), border: M('#a8625a'), word: M('#ffb0a2'), sub: M('#f08070') }
    : { fill: M('#1a1813'), border: M('#2a2820'), word: M('#8a877e'), sub: M('#5a564e') }
  if (!isDefault() && (s === 'StrongPos' || s === 'StrongNeg')) { l.word = isDark() ? '#ffffff' : roles().text; l.sub = alpha(l.word, 200) }
  return l
}
export const tw = (s: string, ...a: unknown[]) => t('seasonal', s, ...a)
export const mono = (px: number, w = 400, ls = 0): F => qmono(px, w, ls)
export const sans = (px: number, w = 400, ls = 0): F => qsans(px, w, ls)
export const prose = (px: number, w = 500): F => cond(px, w)
export const bankShortName = (id: string) => (id === 'FED' ? 'Fed' : id === 'BOE' ? 'BoE' : id === 'BOJ' ? 'BoJ' : id === 'BOC' ? 'BoC' : id === 'ECB' ? tw('ECB') : id === 'SNB' ? tw('SNB') : id)
