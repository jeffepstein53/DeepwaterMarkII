// Interface zoom (the Qt app's app/Zoom): 50, 75, 100, 125 or 150 %, saved as ui.zoom (percent). The Qt app applies it
// at its next launch (QT_SCALE_FACTOR); the webview can change it at once (Tauri: the webview's zoom; a browser: CSS
// zoom on the document), so no restart is asked. Cmd+= / Cmd+- / Cmd+0 (View menu on macOS).
import { get, set } from '../core/settings'
import { inTauri } from '../core/ipc'

export const LEVELS = [50, 75, 100, 125, 150]
export const saved = () => { const v = Number(get('ui.zoom', 100)); return LEVELS.includes(v) ? v : 100 }

export async function apply(level = saved()) {
  if (inTauri) {
    try {
      const { getCurrentWebview } = await import('@tauri-apps/api/webview')
      await getCurrentWebview().setZoom(level / 100)
      return
    } catch (e) { console.warn('[zoom]', e) }
  }
  ;(document.documentElement.style as any).zoom = level === 100 ? '' : String(level / 100)
  window.dispatchEvent(new Event('resize'))
}
export function choose(level: number) {
  if (!LEVELS.includes(level)) level = 100
  set('ui.zoom', level)
  apply(level)
}
/** +1 / -1: the next level up or down; 0: back to 100 %. */
export function step(dir: number) {
  if (dir === 0) { choose(100); return }
  const i = LEVELS.indexOf(saved()) + (dir > 0 ? 1 : -1)
  if (i >= 0 && i < LEVELS.length) choose(LEVELS[i])
}
