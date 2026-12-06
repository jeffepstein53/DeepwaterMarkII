// Screenshot one page of the Tauri interface in WebKit (the engine of the macOS / iOS webview), against the dev bridge,
// in an isolated test profile (never the user's preferences or data). The Qt app's tools/shot.sh, for the new app.
//
//   node tools/shot.mjs <page id> <out.png> [delay ms=8000] [size=1600x1042] [--lang fr] [--theme glacier] [--hook K=V]…
//                       [--hover x,y] [--click x,y[;x,y…]]… [--dblclick x,y]… [--type text]… [--drag x,y;x,y…]… [--hold x,y;x,y…] [--grab-modal <dialog.png>] [--scale 2]
//
// --click: window coordinates; several clicks (one flag with "x,y;x,y", or the flag repeated) are made 0.4 s apart, as
// the Qt app's DW_CLICK (open a menu, then pick an entry). --grab-modal: the open dialog alone saved to that file once
// the clicks are made (the Qt app's DW_GRAB_MODAL).
// Pages' scripted steps: a "[dw-shot] <file>" console line saves the page to that file at that moment (the Qt app's
// "shot:<file>" step, e.g. DW_TECHNICALDATA_STEPS), "[dw-quit]" ends the wait (its "quit" step): the final screenshot is
// then taken at once, so a long delay can serve as a time-out.
//
// Ports: DW_UI_PORT (Vite, default 1420) and DW_BRIDGE_PORT (dev bridge, default 1421); set both to run several
// worktrees at once. Starts the bridge (debug build of crates/dw-dev, built if missing) and Vite when they are not
// already listening, and leaves them running for the next shot (kill them with `node tools/shot.mjs --stop`).
// Env: DW_PROFILE / DW_CACHE_DIR (defaults under $TMPDIR) are passed to the bridge it starts.
// 1600x1042 gives a 1600x966 page area: the reference size.
import { spawn, execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, writeFileSync, readFileSync, unlinkSync, openSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { tmpdir } from 'node:os'
import net from 'node:net'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const UI = Number(process.env.DW_UI_PORT || 1420)
const BR = Number(process.env.DW_BRIDGE_PORT || 1421)
const pidFile = join(root, `.shots/servers-${UI}-${BR}.json`)

const args = process.argv.slice(2)
if (args[0] === '--stop') {
  if (existsSync(pidFile)) { for (const p of JSON.parse(readFileSync(pidFile, 'utf8'))) { try { process.kill(-p) } catch { try { process.kill(p) } catch {} } } unlinkSync(pidFile) }
  process.exit(0)
}
const pos = args.filter((a, i) => !a.startsWith('--') && !(i > 0 && args[i - 1].startsWith('--')))
const opt = (k) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : undefined }
const all = (k) => args.flatMap((a, i) => (a === k ? [args[i + 1]] : []))
const [page, out, delayS = '8000', sizeS = '1600x1042'] = pos
if (!page || !out) { console.error('usage: node tools/shot.mjs <page> <out.png> [delay] [WxH] [--lang fr] [--theme id] [--hook K=V] [--hover x,y] [--click x,y]'); process.exit(2) }
const [W, H] = sizeS.split('x').map(Number)

const listening = (port) => new Promise((r) => { const s = net.connect(port, '127.0.0.1'); s.on('connect', () => { s.end(); r(true) }); s.on('error', () => r(false)) })
const waitPort = async (port, ms) => { const t = Date.now(); while (Date.now() - t < ms) { if (await listening(port)) return true; await new Promise((r) => setTimeout(r, 250)) } return false }

mkdirSync(join(root, '.shots'), { recursive: true })
const pids = existsSync(pidFile) ? JSON.parse(readFileSync(pidFile, 'utf8')) : []
const env = { ...process.env, DW_PROFILE: process.env.DW_PROFILE || join(tmpdir(), 'deepwater-tauri-test-profile'),
  DW_CACHE_DIR: process.env.DW_CACHE_DIR || join(tmpdir(), 'deepwater-test-cache'), DW_BRIDGE_PORT: String(BR) }
for (const h of all('--hook')) { const [k, ...v] = h.split('='); env[k] = v.join('=') }
if (!(await listening(BR)) || all('--hook').length) {
  if (all('--hook').length && (await listening(BR))) console.warn('[shot] bridge already running: env hooks need a fresh bridge (--stop first); URL hooks still apply')
  else {
    execFileSync('cargo', ['build', '-q', '-p', 'dw-dev'], { cwd: join(root, 'src-tauri'), stdio: 'inherit' })
    const log = openSync(join(root, `.shots/bridge-${BR}.log`), 'a')   // its log: .shots/bridge-<port>.log
    const p = spawn(join(root, 'src-tauri/target/debug/dw-dev'), [], { env, detached: true, stdio: ['ignore', log, log] })
    p.unref(); pids.push(p.pid)
    if (!(await waitPort(BR, 20000))) { console.error('bridge did not start'); process.exit(1) }
  }
}
if (!(await listening(UI))) {
  const p = spawn('npx', ['vite', '--port', String(UI)], { cwd: root, env: { ...process.env, DW_UI_PORT: String(UI) }, detached: true, stdio: 'ignore' })
  p.unref(); pids.push(p.pid)
  if (!(await waitPort(UI, 30000))) { console.error('vite did not start'); process.exit(1) }
}
writeFileSync(pidFile, JSON.stringify(pids))

const { webkit } = await import('playwright')
const browser = await webkit.launch()
const ctx = await browser.newContext({ viewport: { width: W, height: H }, deviceScaleFactor: Number(opt('--scale') || 2) })
const pg = await ctx.newPage()
const logs = []
let quit = null
const quitted = new Promise((r) => { quit = r })
const shots = []
pg.on('console', (m) => {
  const text = m.text()
  if (text.startsWith('[dw-shot] ')) { const f = resolve(text.slice(10).trim()); mkdirSync(dirname(f), { recursive: true }); shots.push(pg.screenshot({ path: f }).then(() => console.log(`${f} (step shot)`)).catch((e) => logs.push(`[shot] ${f}: ${e.message}`))) }
  else if (text === '[dw-quit]') quit()
  else if (m.type() === 'error' || m.type() === 'warning') logs.push(`[${m.type()}] ${text}`)
})
pg.on('pageerror', (e) => logs.push(`[pageerror] ${e.message}`))
const q = new URLSearchParams({ page, bridge: String(BR) })
if (opt('--lang')) q.set('lang', opt('--lang'))
if (opt('--theme')) q.set('theme', opt('--theme'))
for (const h of all('--hook')) { const [k, ...v] = h.split('='); q.set(k, v.join('=')) }
await pg.goto(`http://127.0.0.1:${UI}/?${q}`)
await Promise.race([pg.waitForTimeout(Number(delayS)), quitted])
await Promise.all(shots)
const xy = (s) => s.split(',').map(Number)
const clicks = all('--click').flatMap((c) => c.split(';')).filter((c) => c.includes(','))
for (let i = 0; i < clicks.length; i++) { const [x, y] = xy(clicks[i]); await pg.mouse.click(x, y); await pg.waitForTimeout(i + 1 < clicks.length ? 400 : 800) }
// --dblclick x,y then --type text (typed, then Enter): a rename in place, after the clicks
for (const d of all('--dblclick')) { const [x, y] = xy(d); await pg.mouse.dblclick(x, y); await pg.waitForTimeout(400) }
// --drag "x,y;x,y" (pressed at the first point, moved in steps to the next, released) and --hold "x,y;x,y" (the same,
// still pressed at the shot): a drag and drop, after the clicks
const path = (d) => d.split(';').map(xy)
for (const d of all('--drag')) { const [p0, ...ps] = path(d); await pg.mouse.move(...p0); await pg.mouse.down(); for (const p of ps) await pg.mouse.move(...p, { steps: 12 }); await pg.waitForTimeout(300); await pg.mouse.up(); await pg.waitForTimeout(700) }
for (const d of all('--hold')) { const [p0, ...ps] = path(d); await pg.mouse.move(...p0); await pg.mouse.down(); for (const p of ps) await pg.mouse.move(...p, { steps: 12 }); await pg.waitForTimeout(500) }
for (const k of all('--type')) { await pg.keyboard.press('Meta+A'); await pg.keyboard.type(k); await pg.keyboard.press('Enter'); await pg.waitForTimeout(600) }
if (opt('--grab-modal')) {
  const dlg = pg.locator('[role=dialog], .dw-modal, .td-dialog, .ml-modal').last()
  const f = resolve(opt('--grab-modal'))
  mkdirSync(dirname(f), { recursive: true })
  if (await dlg.count()) { await dlg.screenshot({ path: f }); console.log(`${f} (dialog)`) } else console.log('[shot] --grab-modal: no dialog open')
}
if (opt('--hover')) { const [x, y] = xy(opt('--hover')); await pg.mouse.move(x, y); await pg.waitForTimeout(900) }
mkdirSync(dirname(resolve(out)), { recursive: true })
await pg.screenshot({ path: out })
await browser.close()
if (logs.length) console.log(logs.join('\n'))
console.log(`${out} (${W}x${H})`)
