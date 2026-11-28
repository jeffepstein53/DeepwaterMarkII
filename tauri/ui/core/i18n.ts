// Interface language (settings key `ui.language`: "en" | "fr"). French texts are the Qt Linguist translations converted
// to i18n/fr.json (scripts/i18n.mjs), keyed by context (the Qt context: "nav", "news", "global", "charts"…) then English.
//   t('news', 'Calendar')                 → "Calendrier" in French
//   t('global', '%1 of 28 pairs unavailable', n)
// Numbers keep the English format (1,234.56) in both languages; dates and day/month names follow locale().
// Changing the language re-mounts the pages (App keys them on the language).
import fr from '../../i18n/fr.json'
import { get, set } from './settings'

const FR = fr as Record<string, Record<string, string>>
export type Lang = 'en' | 'fr'

export function lang(): Lang { return get<string>('ui.language', 'en') === 'fr' ? 'fr' : 'en' }
export function setLang(l: Lang) { set('ui.language', l) }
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

/** A translator bound to one context: `const tr = ctx('news'); tr('Calendar')`. */
export function ctx(context: string) { return (text: string, ...args: unknown[]) => t(context, text, ...args) }
