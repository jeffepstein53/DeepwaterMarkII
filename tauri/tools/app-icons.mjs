// Makes the app icons from the Deepwater logo (src-tauri/icons/deepwater.svg, drawn on the macOS icon grid: a rounded
// 824 px tile inside 100 px margins), as the Qt app's tools/app_icons did, rendered by WebKit (Playwright):
//   mac       the logo as it is (Apple's grid: margins, rounded tile) → icons/icon.icns (every size of an .iconset,
//             joined by iconutil on macOS; elsewhere by `tauri icon`)
//   win       the tile alone (viewBox 100 100 824 824), its rounded corners transparent → icons/icon.ico (16, 20, 24, 32,
//             40, 48, 64, 96, 128, 256 px PNG images in one .ico, the Qt app's windows/Deepwater.ico) and the PNGs of
//             the window and of Linux (32x32, 64x64, 128x128, 128x128@2x, icon.png) and of the Windows Store logos
//   full      the tile's square to the corners, no hairline edge, opaque (iOS applies its own mask: the Qt app's
//             AppIcon-1024.png) → gen/apple/Assets.xcassets/AppIcon.appiconset/AppIcon-1024.png when that project exists
//   android   adaptive launcher icon (gen/android/app/src/main/res): the globe alone as the foreground (inside the
//             66 dp safe circle of the 108 dp canvas), the tile's gradient as the background; ic_launcher.png and
//             ic_launcher_round.png (before Android 8, and launchers without adaptive icons) from `full`
//   node tools/app-icons.mjs [mac] [win] [full] [android]     (no argument: all of them)
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { tmpdir } from 'node:os'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const icons = join(root, 'src-tauri', 'icons')
const svg = readFileSync(join(icons, 'deepwater.svg'), 'utf8')
// the tile's gradient (<linearGradient id="tile">: top, bottom), read from the logo so a recolour reaches the Android
// background and the opaque iOS / Android fills too
const tileStops = [...(/<linearGradient id="tile"[\s\S]*?<\/linearGradient>/.exec(svg)?.[0] ?? '').matchAll(/stop-color="(#[0-9a-fA-F]{6})"/g)].map((m) => m[1])
const [tileTop, tileBottom] = tileStops.length >= 2 ? tileStops : ['#2a2205', '#0a0702']
const want = new Set(process.argv.slice(2).length ? process.argv.slice(2) : ['mac', 'win', 'full', 'android'])

const crop = (s) => s.replace('viewBox="0 0 1024 1024"', 'viewBox="100 100 824 824"')
const noHairline = (s) => s.replace(/<rect x="101.5"[^>]*stroke-opacity[^>]*\/>/, '')
const variants = {
  mac: svg,
  win: crop(svg),
  full: crop(noHairline(svg.replace(/<rect x="100" y="100" width="824" height="824" rx="[0-9.]+" fill="url\(#tile\)"\/>/,
    '<rect x="0" y="0" width="1024" height="1024" fill="url(#tile)"/>'))),
  // the globe and its glow (r 330) inside the safe circle: 660 px of 1080 ≈ 66 dp of 108 dp
  foreground: noHairline(svg.replace(/<rect x="100" y="100" width="824" height="824" rx="[0-9.]+" fill="url\(#tile\)"\/>/, ''))
    .replace('viewBox="0 0 1024 1024"', 'viewBox="-28 -28 1080 1080"'),
}

const { webkit } = await import('playwright')
const browser = await webkit.launch()
const page = await browser.newPage({ deviceScaleFactor: 1 })
/** PNG bytes of `src` at px x px; `opaque`: on the tile's darkest colour; `round`: a circle (launcher round icon). */
async function render(src, px, { opaque = false, round = false } = {}) {
  await page.setViewportSize({ width: px, height: px })
  const sized = src.replace(/width="1024" height="1024"/, `width="${px}" height="${px}"`)
  await page.setContent(`<html><body style="margin:0;background:${opaque ? tileBottom : 'transparent'}">
    <div style="width:${px}px;height:${px}px;overflow:hidden;${round ? 'border-radius:50%;' : ''}">${sized}</div></body></html>`)
  return page.screenshot({ omitBackground: !opaque, clip: { x: 0, y: 0, width: px, height: px } })
}
const write = (p, bytes) => { mkdirSync(dirname(p), { recursive: true }); writeFileSync(p, bytes); console.log('wrote', p.replace(root + '/', '')) }

/** .ico: a 6-byte header, one 16-byte entry per image, then the PNG files themselves (read by Windows since Vista). */
function ico(pngs) {
  const head = Buffer.alloc(6 + 16 * pngs.length)
  head.writeUInt16LE(0, 0); head.writeUInt16LE(1, 2); head.writeUInt16LE(pngs.length, 4)
  let offset = head.length
  pngs.forEach(([px, png], i) => {
    const e = 6 + 16 * i
    head.writeUInt8(px >= 256 ? 0 : px, e); head.writeUInt8(px >= 256 ? 0 : px, e + 1)   // 0 means 256
    head.writeUInt8(0, e + 2); head.writeUInt8(0, e + 3)                                 // no palette, reserved
    head.writeUInt16LE(1, e + 4); head.writeUInt16LE(32, e + 6)                          // planes, bits per pixel
    head.writeUInt32LE(png.length, e + 8); head.writeUInt32LE(offset, e + 12)
    offset += png.length
  })
  return Buffer.concat([head, ...pngs.map(([, p]) => p)])
}

if (want.has('win')) {
  const sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
  const pngs = []
  for (const px of sizes) pngs.push([px, await render(variants.win, px)])
  write(join(icons, 'icon.ico'), ico(pngs))
  for (const [name, px] of [['32x32.png', 32], ['64x64.png', 64], ['128x128.png', 128], ['128x128@2x.png', 256], ['icon.png', 512],
    ['Square30x30Logo.png', 30], ['Square44x44Logo.png', 44], ['Square71x71Logo.png', 71], ['Square89x89Logo.png', 89],
    ['Square107x107Logo.png', 107], ['Square142x142Logo.png', 142], ['Square150x150Logo.png', 150], ['Square284x284Logo.png', 284],
    ['Square310x310Logo.png', 310], ['StoreLogo.png', 50]])
    write(join(icons, name), await render(variants.win, px))
}

if (want.has('mac')) {
  const tmp = mkdtempSync(join(tmpdir(), 'dw-icons-'))
  const set = join(tmp, 'Deepwater.iconset')
  mkdirSync(set)
  for (const pt of [16, 32, 128, 256, 512])
    for (const scale of [1, 2])
      writeFileSync(join(set, `icon_${pt}x${pt}${scale === 2 ? '@2x' : ''}.png`), await render(variants.mac, pt * scale))
  if (process.platform === 'darwin') execFileSync('iconutil', ['-c', 'icns', set, '-o', join(icons, 'icon.icns')])
  else {
    writeFileSync(join(tmp, 'mac.png'), await render(variants.mac, 1024))
    execFileSync('npx', ['tauri', 'icon', join(tmp, 'mac.png'), '-o', join(tmp, 'out')], { cwd: root, stdio: 'inherit' })
    writeFileSync(join(icons, 'icon.icns'), readFileSync(join(tmp, 'out', 'icon.icns')))
  }
  console.log('wrote src-tauri/icons/icon.icns')
  rmSync(tmp, { recursive: true, force: true })
}

if (want.has('full')) {
  const set = join(root, 'src-tauri', 'gen', 'apple', 'Assets.xcassets', 'AppIcon.appiconset')
  if (existsSync(set)) write(join(set, 'AppIcon-1024.png'), await render(variants.full, 1024, { opaque: true }))
  else console.log('no gen/apple project: the iOS icon is not written')
}

if (want.has('android')) {
  const res = join(root, 'src-tauri', 'gen', 'android', 'app', 'src', 'main', 'res')
  if (!existsSync(res)) console.log('no gen/android project: the Android icons are not written')
  else {
    for (const [d, s] of [['mdpi', 1], ['hdpi', 1.5], ['xhdpi', 2], ['xxhdpi', 3], ['xxxhdpi', 4]]) {
      write(join(res, `mipmap-${d}`, 'ic_launcher.png'), await render(variants.full, Math.round(48 * s), { opaque: true }))
      write(join(res, `mipmap-${d}`, 'ic_launcher_round.png'), await render(variants.full, Math.round(48 * s), { round: true }))
      write(join(res, `mipmap-${d}`, 'ic_launcher_foreground.png'), await render(variants.foreground, Math.round(108 * s)))
    }
    const adaptive = `<?xml version="1.0" encoding="utf-8"?>
<!-- made by tools/app-icons.mjs: the globe on the tile's gradient (src-tauri/icons/deepwater.svg) -->
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@drawable/ic_launcher_tile"/>
    <foreground android:drawable="@mipmap/ic_launcher_foreground"/>
    <monochrome android:drawable="@mipmap/ic_launcher_foreground"/>
</adaptive-icon>
`
    write(join(res, 'mipmap-anydpi-v26', 'ic_launcher.xml'), adaptive)
    write(join(res, 'mipmap-anydpi-v26', 'ic_launcher_round.xml'), adaptive)
    write(join(res, 'drawable', 'ic_launcher_tile.xml'), `<?xml version="1.0" encoding="utf-8"?>
<!-- made by tools/app-icons.mjs: the tile's gradient of src-tauri/icons/deepwater.svg (${tileTop} at the top, ${tileBottom} below) -->
<shape xmlns:android="http://schemas.android.com/apk/res/android" android:shape="rectangle">
    <gradient android:angle="270" android:startColor="${tileTop}" android:endColor="${tileBottom}"/>
</shape>
`)
  }
}
await browser.close()
