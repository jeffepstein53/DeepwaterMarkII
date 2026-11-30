// Interface language (settings key `ui.language`: "en" | "fr"). French texts are in i18n/fr.json (the source; new ones go in
// i18n/fr-tauri.json, merged by scripts/i18n.mjs), keyed by context ("nav", "news", "global", "charts"…) then English.
//   t('news', 'Calendar')                 → "Calendrier" in French
//   t('global', '%1 of 28 pairs unavailable', n)
// Numbers keep the English format (1,234.56) in both languages; dates and day/month names follow locale().
// Changing the language re-mounts the pages (App keys them on the language).
// fr.json (~440 KB) is a chunk of its own, loaded only for French: main.tsx awaits loadLang() before the first render,
// and setLang('fr') loads it before the setting changes, so no text is ever drawn in English first.
import { get, set } from './settings'

type Dict = Record<string, Record<string, string>>
let FR: Dict = {}
let frLoad: Promise<void> | null = null
export type Lang = 'en' | 'fr'

/** Loads the French texts once (a no-op afterwards). */
export function loadFrench(): Promise<void> {
  frLoad ??= import('../../i18n/fr.json').then((m) => { FR = m.default as Dict }, (e) => { frLoad = null; console.error('[i18n]', e) })
  return frLoad
}
/** Before the first render: the texts of the saved language. */
export function loadLang(): Promise<void> { return lang() === 'fr' ? loadFrench() : Promise.resolve() }
/** One context of fr.json ({} until the French is loaded), e.g. the Charts tab's disambiguated messages. */
export function frContext(context: string): Record<string, string> { return FR[context] ?? {} }

export function lang(): Lang { return get<string>('ui.language', 'en') === 'fr' ? 'fr' : 'en' }
export async function setLang(l: Lang) { if (l === 'fr') await loadFrench(); set('ui.language', l) }
export function locale(): string { return lang() === 'fr' ? 'fr-FR' : 'en-US' }

export function fill(text: string, args: unknown[]): string {
  let s = text
  for (let i = args.length; i >= 1; i--) s = s.split(`%${i}`).join(String(args[i - 1]))
  return s
}

/** The text in the interface language, `%1`… filled from args. */
export function t(context: string, text: string, ...args: unknown[]): string {
  const tr = lang() === 'fr' ? FR[context]?.[text] : undefined
  return fill(tr || text, args)
}

/** A Qt plural text ("%n source(s)", translate(…, n)): %n is the count; English resolves "(s)" from it (the Qt app's
 *  EnglishPlurals: "1 source", "3 sources"), French takes the singular form for 0 and 1 (Qt's numerus forms).
 *    tn('sources', '%n source(s)', 3)   tn('ai', '%n call(s) since %1', n, when) */
export function tn(context: string, text: string, n: number, ...args: unknown[]): string {
  let s: string | undefined
  if (lang() === 'fr') s = (Math.abs(n) <= 1 ? FR[context]?.[text + '\u0005one'] : undefined) || FR[context]?.[text]
  if (!s) s = text.split('(s)').join(n === 1 ? '' : 's')
  return fill(s, args).split('%n').join(String(n))
}

/** A translator bound to one context: `const tr = ctx('news'); tr('Calendar')`. */
export function ctx(context: string) { return (text: string, ...args: unknown[]) => t(context, text, ...args) }
