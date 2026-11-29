// The real window's self-test (DW_SELFTEST=1 with a test profile, started by the shell): what the browser bridge cannot
// check. The rpc command and a dw-event coming back, each plugin the pages use answering within the capabilities
// (notification permission, webview zoom, file system, a link opened in the browser with DW_SELFTEST_OPEN=<url>), the
// macOS menu and the window as Rust saw them. The report goes to <profile>/data/selftest.json (app.selftest.report),
// then the app quits by its normal exit, which must kill the child it started (DW_SELFTEST_CHILD: its pid, to check).
import { call, inTauri, on, openWebLink } from '../core/ipc'
import { hook } from '../core/page'

type Check = { ok: boolean; detail?: unknown }
async function check(f: () => Promise<unknown>): Promise<Check> {
  try { return { ok: true, detail: await f() } } catch (e) { return { ok: false, detail: String((e as Error)?.message ?? e) } }
}

export async function runSelfTest() {
  if (!inTauri || !hook('DW_SELFTEST')) return
  const r: Record<string, Check | unknown> = { at: new Date().toISOString(), userAgent: navigator.userAgent }
  r.rpc = await check(() => call<Record<string, string>>('app.env'))
  const env = ((r.rpc as Check).detail ?? {}) as Record<string, string>
  r.event = await check(() => new Promise((res, rej) => {
    const nonce = Math.random().toString(36).slice(2)
    const timer = setTimeout(() => { off(); rej(new Error('no dw-event within 5 s')) }, 5000)
    const off = on<{ nonce: string }>('app.selftest', (p) => { if (p.nonce === nonce) { clearTimeout(timer); off(); res(nonce) } })
    call('app.selftest.ping', { nonce }).catch(rej)
  }))
  r.notification = await check(async () => (await import('@tauri-apps/plugin-notification')).isPermissionGranted())
  r.zoom = await check(async () => { const { getCurrentWebview } = await import('@tauri-apps/api/webview'); await getCurrentWebview().setZoom(1); return 1 })
  r.fs = await check(async () => (await import('@tauri-apps/plugin-fs')).exists(env.DW_SELFTEST_FILE || '/'))
  const url = hook('DW_SELFTEST_OPEN')
  if (url) r.openWebLink = await check(() => openWebLink(url))
  r.menuItems = env.DW_SELFTEST_MENU ?? null
  r.window = env.DW_SELFTEST_WINDOW ?? null
  r.childPid = env.DW_SELFTEST_CHILD ?? null
  r.methods = await check(async () => (await call<string[]>('rpc.methods')).length)
  // the on-device EN→FR translator (macOS: the dw-translate helper; iOS: the Swift library inside the app): one headline
  // (up to 20 s), then its state (MissingPack where the French pack is not downloaded)
  r.translate = await check(async () => {
    const out = await Promise.race([call<string[]>('translate.texts', { texts: ['The Fed holds rates'], lang: 'fr' }), new Promise((res) => setTimeout(() => res(null), 20_000))])
    return { out, state: await call('translate.state') }
  })
  r.platform = { maxTouchPoints: navigator.maxTouchPoints, inner: `${innerWidth}x${innerHeight}` }
  await call('app.selftest.report', r)
}
