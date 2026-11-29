// One page at the laptop/desktop size matrix (the Qt app's tools/sizes.sh), with tools/shot.mjs: WebKit against the dev
// bridge, so sizes larger than this screen work. Sizes are window client sizes; the page area is the size minus the
// header. Same ports, profile and cache variables as shot.mjs (an isolated test profile).
//
//   node tools/sizes.mjs <page id> <out dir> [delay ms=9000] [sizes…] [--lang fr] [--theme id] [--hook K=V]…
import { spawnSync } from 'node:child_process'
import { mkdirSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const DEFAULT_SIZES = ['1024x600', '1280x680', '1366x700', '1440x820', '1536x780', '1600x1042', '1728x1080', '1920x1000', '2560x1360', '3440x1360']
const args = process.argv.slice(2)
const flags = []
const pos = []
for (let i = 0; i < args.length; i++) {
  if (args[i].startsWith('--')) { flags.push(args[i], args[i + 1]); i++ } else pos.push(args[i])
}
const [page, outDir, delay = '9000', ...sizes] = pos
if (!page || !outDir) { console.error('usage: node tools/sizes.mjs <page> <out dir> [delay] [WxH…] [--lang fr] [--theme id] [--hook K=V]'); process.exit(2) }
mkdirSync(resolve(outDir), { recursive: true })
let failed = 0
for (const s of sizes.length ? sizes : DEFAULT_SIZES) {
  const out = join(resolve(outDir), `${page.replace(/\//g, '_')}_${s}.png`)
  // scale 1: the matrix's big sizes stay light; the window's own pixels, as the Qt offscreen renderer gave them
  const r = spawnSync(process.execPath, [join(here, 'shot.mjs'), page, out, delay, s, '--scale', '1', ...flags], { stdio: ['ignore', 'pipe', 'inherit'], encoding: 'utf8' })
  if (r.status !== 0) { console.log(`failed ${s}`); failed++ } else console.log(out)
}
process.exit(failed ? 1 : 0)
