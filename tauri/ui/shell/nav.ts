// Navigation table (the Qt app's src/app/Pages.cpp). Labels and descriptions are English; t('nav', …) translates them.
// The user's custom tabs (shell/customtabs.ts) follow the built-in ones in TABS: their labels are the user's own, never
// translated (tabLabel, subLabel).
import { t } from '../core/i18n'

export interface SubTab { id: string; label: string; description: string }
export interface MainTab { id: string; label: string; subs: SubTab[]; custom?: boolean }

export const TABS: MainTab[] = [
  { id: 'global', label: 'Global', subs: [
      { id: 'overview', label: 'Overview', description: "The command post: market tape, Squawk wire, risk appetite, currency strength, central banks and world map." },
      { id: 'session-recap', label: 'Session Recap', description: "The recap of each session (Tokyo, London, New York): key moves, top headlines and data released." },
      { id: 'market-hours', label: 'Market Hours', description: "The four FX sessions live on your own clock, their overlaps and a countdown to every open." },
  ] },
  { id: 'news', label: 'News', subs: [
      { id: 'calendar', label: 'Calendar', description: "The economic calendar: actual, forecast, previous, impact and the range of bank forecasts." },
      { id: 'news-feed', label: 'News Feed', description: "Financial news as a visual feed, with the lead story, latest headlines and macro, inflation and earnings filters." },
      { id: 'bank-research', label: 'Bank Research', description: "Notes and forecasts from the major investment banks, gathered and sorted by institution." },
      { id: 'squawk', label: 'Squawk', description: "The real-time wire: headlines, data releases and price moves, timestamped to the second." },
  ] },
  { id: 'economy', label: 'Economy', subs: [
      { id: 'macro', label: 'Macro', description: "The macro globe: rates, inflation, growth and unemployment for each economy with history back to 2001." },
      { id: 'rates', label: 'Rates', description: "Central bank rate probabilities, meeting by meeting, and the implied path." },
      { id: 'activity', label: 'Activity', description: "Industrial activity seen from space: the NO2 that factories and power plants give off over 22 industrial regions, day by day, against a year earlier." },
  ] },
  { id: 'geo', label: 'Geo', subs: [
      { id: 'geo', label: 'Geo', description: "The world of raw materials: where commodities come from, their live prices, the health of the crops seen from space, and the sea lanes of container ships and tankers." },
      { id: 'history', label: 'History', description: "The history of sea traffic since 2019: ships through the 28 chokepoints, the world's port calls and Russia's tanker exports, replayed on a globe with a monthly heat map." },
  ] },
  { id: 'positioning', label: 'Positioning', subs: [
      { id: 'retail-sentiment', label: 'Retail Sentiment', description: "Retail traders' long / short positioning on every pair, and how it moves." },
      { id: 'cot', label: 'COT', description: "The Commitment of Traders report by trader category, as charts and tables." },
      { id: 'bank-positioning', label: 'Bank Positioning', description: "Banks' bias and positioning, currency by currency and asset class by asset class." },
      { id: 'risk-sentiment', label: 'Risk Sentiment', description: "The risk-on / risk-off gauge and its drivers: volatility, credit, equities, safe havens." },
  ] },
  { id: 'market', label: 'Market', subs: [
      { id: 'markets-watch', label: 'Markets Watch', description: "More than 100 live markets: currencies, indices, commodities, stocks and crypto." },
      { id: 'seasonality', label: 'Seasonality', description: "Seasonal behaviour over up to 20 years: average path, win rate, weekday and month effects." },
      { id: 'fundamental-heatmap', label: 'Fundamental Heatmap', description: "Currencies scored on their fundamentals: growth, inflation, rates, employment." },
      { id: 'technical-heatmap', label: 'Technical Heatmap', description: "Every market's technical signals at a glance: trend, momentum, volatility." },
      { id: 'liquidity', label: 'Liquidity', description: "Liquidity zones and key levels for each instrument, with the market's current state." },
  ] },
  { id: 'charts', label: 'Charts', subs: [
      { id: 'charts', label: 'Charts', description: "Charts with 88 indicators, drawings, alerts, screener, heatmap, strategy tester, bar replay and paper trading." },
  ] },
  { id: 'account', label: 'Account', subs: [
      { id: 'track-record', label: 'Track Record', description: "Your trading journal: statistics, drawdown, streaks, an MT4, MT5 and cTrader sync." },
      { id: 'risk-calculator', label: 'Risk Calculator', description: "Position size, risk in currency and risk / reward computed before you enter." },
  ] },
  { id: 'notes', label: 'Notes', subs: [
      { id: 'notes', label: 'Notes', description: "Your notes, as in Apple Notes: headings, lists, checklists, bold, highlights and links, and drawings made with the mouse, a pen or a finger." },
  ] },
  { id: 'data', label: 'Data', subs: [
      { id: 'macro-data', label: 'Macro data', description: "Every economic fact Deepwater records, real or forecast, linked in chains per indicator." },
      { id: 'technical-data', label: 'Technical data', description: "Market bars of the pairs you record, on the timeframes and from the day you choose, with their indicators, for machine learning." },
  ] },
  { id: 'ai', label: 'AI', subs: [
      { id: 'models', label: 'LLM', description: "Language models: local models from the Hugging Face Hub, and integrations such as Claude Code, to load into the cubes." },
      { id: 'agents', label: 'Agents', description: "Four isolated environments: drag a downloaded model onto a cube to load it." },
      { id: 'ml', label: 'ML', description: "Machine learning: build and train supervised, unsupervised, semi-supervised, self-supervised and reinforcement models on Deepwater's data or your CSV files." },
  ] },
  { id: 'sources', label: 'Sources', subs: [
      { id: 'sources', label: 'Data Sources', description: "Every source Deepwater reads: status, keys and passwords, and a switch to turn each one off." },
      { id: 'sources-graph', label: 'Sources graph', description: "Where Deepwater's data comes from, and which tabs use it." },
  ] },
]

/** How many of TABS are Deepwater's own (the custom tabs come after them). */
export const BUILTIN_TABS = TABS.length
export const tabLabel = (tb: MainTab) => (tb.custom ? tb.label : t('nav', tb.label))
export const subLabel = (tb: MainTab, s: SubTab) => (tb.custom ? s.label : t('nav', s.label))
export const subDescription = (s: SubTab) => t('nav', s.description)

export const pageId = (main: string, sub: string) => `${main}/${sub}`
export const allPageIds = () => TABS.flatMap((m) => m.subs.map((s) => pageId(m.id, s.id)))
export function findPage(id: string): { main: number; sub: number } | null {
  for (let i = 0; i < TABS.length; i++) {
    const j = TABS[i].subs.findIndex((s) => pageId(TABS[i].id, s.id) === id)
    if (j >= 0) return { main: i, sub: j }
  }
  return null
}
