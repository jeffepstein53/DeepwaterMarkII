// Launch timings of the interface (dw-core/src/startup.rs logs them with Rust's own): each step as a Unix time in ms
// (the webview's navigation start is performance.timeOrigin), reported once the first page is painted.
import { call } from '../core/ipc'

const marks: Record<string, number> = { navigation: performance.timeOrigin }
const at = () => performance.timeOrigin + performance.now()

/** A step of the launch (`script`, `settings`, `fonts`, `render` …). */
export function startupMark(name: string) { if (!(name in marks)) marks[name] = at() }
startupMark('script')

const frame = () => new Promise<void>((r) => requestAnimationFrame(() => r()))

/** Waits for the shown page's first commit in the DOM and the frame after it, then sends the timings to Rust. */
export async function reportFirstPaint() {
  const t0 = performance.now()
  for (;;) {
    await frame()
    const page = document.querySelector<HTMLElement>('.dw-page:not([hidden])')
    if (page?.firstElementChild) {
      startupMark('commit')
      await frame()
      startupMark('painted')
      await call('app.startup', { page: page.dataset.page ?? '', marks }).catch(() => {})
      return
    }
    if (performance.now() - t0 > 60_000) return
  }
}
