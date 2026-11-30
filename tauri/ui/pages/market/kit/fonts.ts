// Faces the Market canvases paint with. A canvas does not load a web font by itself: a face no DOM text has used yet
// (Rajdhani SemiBold of the seasonality pie, say) is drawn in a fallback font until something else loads it, and
// main.tsx's `document.fonts.ready` only waits for the faces already in use. The Market pages load these before they mount.
const FACES = [
  '500 12px Rajdhani', '600 12px Rajdhani', '700 12px Rajdhani',
  '600 12px "Chakra Petch"', '700 12px "Chakra Petch"',
  '400 12px Inter', '700 12px Inter', '400 12px "JetBrains Mono"', '800 12px "JetBrains Mono"',
]
let ready: Promise<void> | null = null
export function marketFonts(): Promise<void> {
  if (!ready) ready = Promise.all(FACES.map((f) => document.fonts.load(f).catch(() => []))).then(() => undefined)
  return ready
}
