// Typed wrappers of the banks services (Rust: crates/dw-positioning/src/banks): the bank registry with SEC EDGAR total
// assets and filings, the research library (ING THINK notes + PDFs, the US banks' podcast and video feeds), the ING
// forecast tables and the calls Deepwater derives from them.
// Events: 'banks' {kind: 'assets' | 'filings' | 'forecasts'} as answers land, 'research' when the library changes.
//   PDF rendering is the interface's job (pdf.js): research.pdfData(id) gives the bytes (base64).
import { call } from '../core/ipc'
import { t } from '../core/i18n'

export type ResearchUse = 'full' | 'linkOnly' | 'excluded' | 'none'
export interface BankLogo { bg: string; fg: string; mark: string; shape: 0 | 1 | 2 | 3 | 4 }
export interface Bank {
  id: string; name: string; legalName: string; shortName: string; ticker: string; cik: number; taxonomy: string
  currency: string; region: 'Americas' | 'Europe' | 'Asia'; country: string; city: string; lat: number; lon: number
  systemic: boolean; fsb: string; research: ResearchUse; researchName: string; researchUrl: string; researchWhy: string
  logo: BankLogo
  /** texts in the interface language */
  cityText: string; fsbText: string; researchWhyText: string; regionText: string
}
export interface Assets { value: number | null; currency: string; asOf: string | null; form: string; filed: string | null; text: string }
export interface Filing { bankId: string; form: string; filed: string | null; description: string; url: string }
export const banks = {
  list: (f: { systemic?: boolean; research?: ResearchUse } = {}) => call<Bank[]>('banks.list', f),
  bank: (id: string) => call<Bank | null>('banks.bank', { id }),
  /** Starts the EDGAR requests once (cached 1 day); returns what is in hand. Re-read on 'banks' {kind:'assets'}. */
  assets: () => call<{ source: string; assets: Record<string, Assets> }>('banks.assets'),
  /** Recent 10-K/10-Q/20-F/40-F/6-K/8-K of the registry banks, newest first. */
  filings: () => call<Filing[]>('banks.filings'),
}

export interface Note {
  id: string; bankId: string; type: string; topic: string; title: string; summary: string; url: string; pdfUrl: string
  published: string | null
  /** cached PDF path when downloaded */
  localFile: string
}
export interface ResearchInfo { publishedToday: number; librarySize: number; types: string[]; sources: string[]; lastUpdate: string | null }
export const research = {
  /** Polls the feeds (at most every 15 min); 'research' events as they land. */
  refresh: () => call<void>('research.refresh'),
  notes: (bankId = '') => call<Note[]>('research.notes', { bankId }),
  note: (id: string) => call<Note | null>('research.note', { id }),
  info: () => call<ResearchInfo>('research.info'),
  /** Downloads the note's PDF into the cache once: {file, error}. */
  fetchPdf: (id: string) => call<{ file: string; error: string }>('research.fetchPdf', { id }),
  /** The PDF bytes, base64 (downloaded first when needed). */
  pdfData: (id: string) => call<string>('research.pdfData', { id }),
  /** Copies the PDF to a path (a folder: the PDF's own name inside it); returns the written path. */
  savePdf: (id: string, dest: string) => call<string>('research.savePdf', { id, dest }),
  /** iOS: the system print sheet for the PDF (false elsewhere: the webview prints). */
  print: (id: string) => call<boolean>('research.print', { id }),
  /** iOS: the PDF in the system viewer (false elsewhere: the default viewer opens the file). */
  preview: (id: string) => call<boolean>('research.preview', { id }),
}
/** "ARTICLE" / plural "ARTICLES" in the interface language. */
export function typeLabel(type: string, plural = false): string {
  const p: Record<string, [string, string]> = { ARTICLE: ['ARTICLE', 'ARTICLES'], SNAP: ['SNAP', 'SNAPS'], OPINION: ['OPINION', 'OPINIONS'],
    REPORT: ['REPORT', 'REPORTS'], BUNDLE: ['BUNDLE', 'BUNDLES'], FORECASTS: ['FORECASTS', 'FORECASTS'], PODCAST: ['PODCAST', 'PODCASTS'], VIDEO: ['VIDEO', 'VIDEOS'] }
  const x = p[type]
  return x ? t('banks', x[plural ? 1 : 0]) : plural ? type + 'S' : type
}

// ------------------------------------------------------------------------------------------------ forecasts
export type AssetClass = 'FX' | 'AsiaEmFx' | 'Commodities' | 'Indices' | 'Rates' | 'Crypto'
export const ASSET_CLASSES: AssetClass[] = ['FX', 'AsiaEmFx', 'Commodities', 'Indices', 'Rates', 'Crypto']
export interface Quarter { year: number; q: number }
export interface QuarterView extends Quarter { label: string; end: string | null }
export interface ForecastMarket { id: string; display: string; name: string; cls: AssetClass; spot: string; spotToForecast: number; unit: string; decimals: number }
export interface Forecast { bankId: string; marketId: string; quarter: Quarter; value: number; average: boolean; revised: string | null; source: string }
export type Bias = 'LONG' | 'SHORT' | 'RANGE'
export interface Call { bankId: string; marketId: string; bias: Bias; horizon: Quarter; forecast: number; spot: number; change: number; revised: string | null }
export interface ClassSummary { longs: number; shorts: number; ranges: number; banks: number; covered: number; universe: number }
export interface ClassInfo { cls: AssetClass; name: string; subtitle: string; threshold: number; universe: number }
export const forecasts = {
  /** Reads the ING THINK tables (cached 6 h). */
  refresh: () => call<{ loaded: boolean; error: string }>('forecasts.refresh'),
  state: () => call<{ loaded: boolean; error: string; banksIncluded: string[] }>('forecasts.state'),
  classes: () => call<ClassInfo[]>('forecasts.classes'),
  markets: (cls?: AssetClass) => call<ForecastMarket[]>('forecasts.markets', { cls }),
  get: (marketId = '') => call<Forecast[]>('forecasts.get', { marketId }),
  banksFor: (marketId: string) => call<string[]>('forecasts.banksFor', { marketId }),
  /** Calls from the QuoteHub's live quotes (subscribe spotSymbols() first) or `spots` (symbol → price). */
  calls: (cls: AssetClass, spots: Record<string, number> = {}) => call<Call[]>('forecasts.calls', { cls, spots }),
  summary: (cls: AssetClass, spots: Record<string, number> = {}) => call<ClassSummary>('forecasts.summary', { cls, spots }),
  spotSymbols: () => call<string[]>('forecasts.spotSymbols'),
  /** FX + Asia/EM pairs with forecasts, most covered first. */
  fxPairs: () => call<string[]>('forecasts.fxPairs'),
  /** The overlay's columns: this quarter, the next ones, then Q4 two years ahead. */
  upcoming: (n = 6) => call<QuarterView[]>('forecasts.upcoming', { n }),
}
export const quarterLabel = (q: Quarter) => t('banks', "Q%1 '%2", q.q, String(q.year % 100).padStart(2, '0'))
export function quarterEnd(q: Quarter): Date { return new Date(Date.UTC(q.year, q.q * 3, 0)) }
