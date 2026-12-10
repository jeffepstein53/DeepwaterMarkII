// Country flag (public/flags/<iso2>.svg). Accepts ISO-2 ("us"), currency ("USD" → us, "EUR" → eu) or ISO-3 ("USA").
const CCY: Record<string, string> = {
  USD: 'us', EUR: 'eu', GBP: 'gb', JPY: 'jp', CHF: 'ch', CAD: 'ca', AUD: 'au', NZD: 'nz', CNY: 'cn', CNH: 'cn', HKD: 'hk',
  SGD: 'sg', SEK: 'se', NOK: 'no', DKK: 'dk', PLN: 'pl', CZK: 'cz', HUF: 'hu', TRY: 'tr', ZAR: 'za', MXN: 'mx', BRL: 'br',
  INR: 'in', KRW: 'kr', RUB: 'ru', ILS: 'il', THB: 'th', IDR: 'id', MYR: 'my', PHP: 'ph', TWD: 'tw', CLP: 'cl', COP: 'co',
  ARS: 'ar', SAR: 'sa', AED: 'ae', ISK: 'is', RON: 'ro', BGN: 'bg',
}
const ISO3: Record<string, string> = {
  USA: 'us', GBR: 'gb', DEU: 'de', FRA: 'fr', ITA: 'it', ESP: 'es', JPN: 'jp', CHN: 'cn', CAN: 'ca', AUS: 'au', NZL: 'nz',
  CHE: 'ch', SWE: 'se', NOR: 'no', DNK: 'dk', NLD: 'nl', BEL: 'be', AUT: 'at', IRL: 'ie', PRT: 'pt', GRC: 'gr', FIN: 'fi',
  POL: 'pl', CZE: 'cz', HUN: 'hu', TUR: 'tr', ZAF: 'za', MEX: 'mx', BRA: 'br', IND: 'in', KOR: 'kr', RUS: 'ru', ISR: 'il',
  SGP: 'sg', HKG: 'hk', EMU: 'eu', EA: 'eu', EUZ: 'eu', ARG: 'ar', CHL: 'cl', COL: 'co', IDN: 'id', SAU: 'sa', THA: 'th',
}
export function iso2(code: string): string {
  const c = code.trim().toUpperCase()
  if (c.length === 2) return c === 'UK' ? 'gb' : c.toLowerCase()
  return CCY[c] ?? ISO3[c] ?? c.slice(0, 2).toLowerCase()
}
export const flagUrl = (code: string) => `/flags/${iso2(code)}.svg`
export function Flag({ code, w = 18, h = 12, style }: { code: string; w?: number; h?: number; style?: React.CSSProperties }) {
  return <img className="dw-flag" src={flagUrl(code)} width={w} height={h} alt="" style={style} draggable={false} />
}
/** Flag image for canvases (cached HTMLImageElement; repaint on its load). */
const imgs = new Map<string, HTMLImageElement>()
/** who waits for each image still loading: one load listener per image, not one per paint (a canvas asks every frame;
 *  the same repaint function is called once) */
const waiting = new Map<HTMLImageElement, Set<() => void>>()
export function flagImage(code: string, onLoad?: () => void): HTMLImageElement {
  const k = iso2(code)
  let i = imgs.get(k)
  if (!i) {
    const img = i = new Image()
    const done = (ok: boolean) => { const w = waiting.get(img); waiting.delete(img); if (ok) w?.forEach((f) => f()) }
    img.addEventListener('load', () => done(true), { once: true })
    img.addEventListener('error', () => done(false), { once: true })
    img.src = `/flags/${k}.svg`
    imgs.set(k, img)
  }
  if (!i.complete && onLoad) {
    let w = waiting.get(i)
    if (!w) waiting.set(i, w = new Set())
    w.add(onLoad)
  }
  return i
}
