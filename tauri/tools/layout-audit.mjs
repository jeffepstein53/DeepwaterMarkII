// The layout audit with captures (the Qt app's `--layout-audit dir`, which saved <page>@<w>x<h>.png beside its report),
// in WebKit against the dev bridge, as tools/shot.mjs: every page (or the listed ones) alone at each size, the scan of
// ui/shell/audit.ts (MIN, CUT, TEXT, HSCROLL) → <dir>/report.txt and <dir>/<page>@<w>x<h>.png. The app's own
// `Deepwater --layout-audit dir` runs the same scan in the real window (no captures there).
//
//   node tools/layout-audit.mjs <dir> [--audit-sizes 1024x600,1280x720,1440x900,1728x1052] [--audit-pages a/b,c/d]
//                               [--audit-load ms=5000] [--lang fr] [--theme id]
//
// Ports, profile and cache as tools/shot.mjs (which starts the bridge and Vite when they are not running: run one shot
// first, `node tools/shot.mjs --stop` at the end).
import { mkdirSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const args = process.argv.slice(2)
const opt = (k, d) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : d }
const dir = resolve(args.find((a, i) => !a.startsWith('--') && !(i > 0 && args[i - 1].startsWith('--'))) ?? '')
if (!args.length || args[0].startsWith('--')) { console.error('usage: node tools/layout-audit.mjs <dir> [--audit-sizes …] [--audit-pages …] [--audit-load ms]'); process.exit(2) }
const UI = Number(process.env.DW_UI_PORT || 1420), BR = Number(process.env.DW_BRIDGE_PORT || 1421)
const sizes = opt('--audit-sizes', '1024x600,1280x720,1440x900,1728x1052').split(',').map((s) => s.split('x').map(Number))
const load = Number(opt('--audit-load', '5000'))
mkdirSync(dir, { recursive: true })

const { webkit } = await import('playwright')
const browser = await webkit.launch()
const ctx = await browser.newContext({ viewport: { width: sizes[0][0], height: sizes[0][1] } })
const pg = await ctx.newPage()
const url = (page) => {
  const q = new URLSearchParams({ page, bridge: String(BR), DW_NO_PRELOAD: '1' })
  if (opt('--lang')) q.set('lang', opt('--lang'))
  if (opt('--theme')) q.set('theme', opt('--theme'))
  return `http://127.0.0.1:${UI}/?${q}`
}
await pg.goto(url('global/overview'))
await pg.waitForFunction(() => !!window.__dwAudit, null, { timeout: 30000 })
const pages = opt('--audit-pages') ? opt('--audit-pages').split(',') : await pg.evaluate(async () => (await import('/ui/shell/nav.ts')).allPageIds())
const out = []
let total = 0
for (const id of pages) {
  await pg.setViewportSize({ width: sizes[0][0], height: sizes[0][1] })
  await pg.goto(url(id))   // the page alone: nothing else built
  await pg.waitForTimeout(load)
  const shown = await pg.evaluate(() => document.querySelector('.dw-page:not([hidden])')?.getAttribute('data-page'))
  if (shown !== id) { out.push(`${id} UNKNOWN`); continue }
  for (const [w, h] of sizes) {
    await pg.setViewportSize({ width: w, height: h })
    await pg.waitForTimeout(600)
    const lines = await pg.evaluate((tag) => window.__dwAudit.scan(tag), `${id} @${w}x${h}`)
    total += lines.filter((l) => !/ {3}WIDE /.test(l)).length
    out.push(...lines)
    await pg.screenshot({ path: join(dir, `${id.replace('/', '_')}@${w}x${h}.png`) })
  }
  writeFileSync(join(dir, 'report.txt'), out.join('\n') + '\n')
  console.log(`${id}: ${out.filter((l) => l.startsWith(id + ' ')).length} findings`)
}
out.push(`total ${total}`)
writeFileSync(join(dir, 'report.txt'), out.join('\n') + '\n')
await browser.close()
console.log(`${join(dir, 'report.txt')}: total ${total}`)
