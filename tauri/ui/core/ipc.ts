// The one way the interface talks to Rust.
//   const rows = await call<CotRow[]>('cot.report', { market: 'EUR' })
//   const off = on<{ quotes: Quote[] }>('quotes', (p) => ...)   // returns the unsubscribe function
// Inside Tauri: the `rpc` command and the window event `dw-event`. In a browser (Vite dev server, headless screenshots):
// the dev bridge (src-tauri/crates/dw-dev) at http://127.0.0.1:<bridge port> — ?bridge=<port> in the page URL,
// VITE_DW_BRIDGE_PORT, or 1421.

type Listener = (payload: any) => void
const listeners = new Map<string, Set<Listener>>()

export const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

function bridgeBase(): string {
  const q = new URLSearchParams(location.search).get('bridge')
  const port = q || (import.meta.env.VITE_DW_BRIDGE_PORT as string | undefined) || '1421'
  return `http://127.0.0.1:${port}`
}

let tauriInvoke: ((cmd: string, args: any) => Promise<any>) | null = null
async function invoke(cmd: string, args: any) {
  if (!tauriInvoke) tauriInvoke = (await import('@tauri-apps/api/core')).invoke
  return tauriInvoke(cmd, args)
}

// The page a background preload is building (the Qt app's net::BackgroundScope): the calls made while it is set carry
// it, and their requests wait behind every other request to their host until the page is opened (net.promote).
let backgroundTag: string | null = null
/** Runs `f` with every call it makes (synchronously) tagged as a background preload of page `tag`. */
export function withBackground<T>(tag: string, f: () => T): T {
  const was = backgroundTag
  backgroundTag = tag
  try { return f() } finally { backgroundTag = was }
}

/** Calls a Rust method registered with `r.method(name, …)`. Rejects with the error text. */
export function call<T = any>(method: string, args?: unknown): Promise<T> {
  return callTagged<T>(method, args, backgroundTag)
}

async function callTagged<T>(method: string, args: unknown, bg: string | null): Promise<T> {
  if (inTauri) return (await invoke('rpc', bg ? { method, args: args ?? null, bg } : { method, args: args ?? null })) as T
  const res = await fetch(`${bridgeBase()}/rpc`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(bg ? { method, args: args ?? null, bg } : { method, args: args ?? null }),
  })
  const j = await res.json()
  if ('error' in j) throw new Error(j.error)
  return j.ok as T
}

function dispatch(topic: string, payload: unknown) {
  const set = listeners.get(topic)
  if (set) for (const l of [...set]) { try { l(payload) } catch (e) { console.error(`[ipc] listener of ${topic}`, e) } }
}

let started = false
function startEvents() {
  if (started) return
  started = true
  if (inTauri) {
    import('@tauri-apps/api/event').then(({ listen }) => listen<{ topic: string; payload: unknown }>('dw-event', (e) => dispatch(e.payload.topic, e.payload.payload)))
  } else {
    const es = new EventSource(`${bridgeBase()}/events`)
    es.onmessage = (m) => { try { const e = JSON.parse(m.data); dispatch(e.topic, e.payload) } catch { /* keep-alive */ } }
  }
}

/** Listens to a Rust event (`dw_core::events::emit(topic, …)`). Returns the unsubscribe function. */
export function on<T = any>(topic: string, cb: (payload: T) => void): () => void {
  startEvents()
  let set = listeners.get(topic)
  if (!set) listeners.set(topic, (set = new Set()))
  set.add(cb as Listener)
  return () => { set!.delete(cb as Listener) }
}

/** Opens a link from outside data in the browser: http and https only (relative links resolved against base). */
export async function openWebLink(link: string, base?: string): Promise<boolean> {
  let u: URL
  try { u = new URL(link, base) } catch { return false }
  if (u.protocol !== 'http:' && u.protocol !== 'https:') return false
  if (inTauri) { const { openUrl } = await import('@tauri-apps/plugin-opener'); await openUrl(u.toString()) }
  else window.open(u.toString(), '_blank', 'noopener')
  return true
}

/** Opens one of Deepwater's folders in Finder / Explorer, or a bank-research PDF in the default viewer. No-op in a
 *  browser. Through the app's `open_path` command (src-tauri/src/lib.rs), not plugin-opener: it opens only Deepwater's
 *  own folders and cached PDFs, and only reveals anything else (the page cannot launch a program). */
export async function openPath(path: string): Promise<void> {
  if (!inTauri) { console.info('[openPath]', path); return }
  await invoke('open_path', { path })
}

/** The bytes of a file the user picked in a dialog (a path, or an Android content:// URI). Through the app's
 *  `read_picked` command (src-tauri/src/lib.rs), not plugin-fs: it reads only what a dialog gave. */
export async function readPickedFile(target: string): Promise<Uint8Array> {
  const r = await invoke('read_picked', { target })
  return new Uint8Array(r as ArrayBuffer)
}

/** Writes `content` to the file a save dialog named (a path, or an Android content:// URI): `write_picked`, which
 *  writes only there. */
export async function writePickedFile(target: string, content: string | Uint8Array | Blob): Promise<void> {
  const bytes = typeof content === 'string' ? new TextEncoder().encode(content)
    : content instanceof Uint8Array ? content : new Uint8Array(await content.arrayBuffer())
  if (!tauriInvoke) tauriInvoke = (await import('@tauri-apps/api/core')).invoke
  const raw = tauriInvoke as unknown as (cmd: string, args: Uint8Array, o: { headers: Record<string, string> }) => Promise<void>
  await raw('write_picked', bytes, { headers: { target: encodeURIComponent(target) } })
}

/** A CSV picked as a URI (Android content://) copied into the ML data sets folder: the path the ML services read. */
export async function stagePickedCsv(target: string): Promise<string> {
  return invoke('stage_picked_csv', { target })
}

/** Tells the app whether the window is split in two panes (App, Cmd+B): the macOS menu's Quit (Cmd+Q) then closes the
 *  focused pane instead of quitting (src-tauri/src/lib.rs). No-op in a browser. */
export function setSplitView(on: boolean) {
  if (inTauri) invoke('split_view', { on }).catch((e) => console.error('[split]', e))
}
