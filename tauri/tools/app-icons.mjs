// The app icons from the Deepwater logo (src-tauri/icons/deepwater.svg, drawn on the macOS icon grid: a rounded 824 px
// tile inside 100 px margins). The Qt app's tools/app_icons, for the Tauri app (renders in WebKit, through Playwright):
//   mac   the logo as it is (the grid is Apple's), every size of an .iconset, joined by iconutil (macOS only)
//                                                                         → src-tauri/icons/icon.icns
//   win   the tile alone (viewBox 100 100 824 824: Windows icons fill their square), its rounded corners left
//         transparent, 16 … 256 px as PNG images in one .ico (the exe, the taskbar, the shortcuts, the installer)
//                                                                         → src-tauri/icons/icon.ico
//         and the PNG sizes tauri.conf.json lists (Linux)                 → src-tauri/icons/{32x32,64x64,128x128,128x128@2x,icon}.png
//   ios   a full square, opaque, no rounded corners (iOS applies its own mask): the tile's square kept, its gradient
//         filled to the corners, its hairline edge left out, 1024 x 1024 without alpha
//                                                                         → src-tauri/gen/apple/Assets.xcassets/AppIcon.appiconset/AppIcon-1024.png
//   node tools/app-icons.mjs [mac|win|ios …]   (all three by default)
import { webkit } from 'playwright'
import { execFileSync } from 'node:child_process'
import { mkdirSync, readFileSync, rmSync, writeFileSync, mkdtempSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { tmpdir } from 'node:os'
import zlib from 'node:zlib'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const icons = join(root, 'src-tauri/icons')
const svg = readFileSync(join(icons, 'deepwater.svg'), 'utf8')
const want = process.argv.slice(2).length ? process.argv.slice(2) : ['mac', 'win', 'ios']

// ---- PNG encoding (RGBA, or RGB without alpha for iOS)
const crcTable = Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0 })
const crc32 = (b) => { let c = 0xffffffff; for (const x of b) c = crcTable[(c ^ x) & 0xff] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0 }
function chunk(type, data) {
  const len = Buffer.alloc(4); len.writeUInt32BE(data.length)
  const td = Buffer.concat([Buffer.from(type, 'ascii'), data])
  const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(td))
  return Buffer.concat([len, td, crc])
}
function png(rgba, w, h, alpha = true) {
  const ch = alpha ? 4 : 3
  const raw = Buffer.alloc((w * ch + 1) * h)
  for (let y = 0; y < h; y++) {
    raw[y * (w * ch + 1)] = 0
    for (let x = 0; x < w; x++) for (let c = 0; c < ch; c++) raw[y * (w * ch + 1) + 1 + x * ch + c] = rgba[(y * w + x) * 4 + c]
  }
  const ihdr = Buffer.alloc(13)
  ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = alpha ? 6 : 2; ihdr[10] = 0; ihdr[11] = 0; ihdr[12] = 0
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', zlib.deflateSync(raw, { level: 9 })), chunk('IEND', Buffer.alloc(0))])
}

const browser = await webkit.launch()
const page = await browser.newPage()
/** RGBA pixels of the SVG drawn at px x px (background: a CSS colour, or transparent). */
async function render(text, px, background = '') {
  const b64 = await page.evaluate(async ({ text, px, background }) => {
    const img = new Image()
    img.src = 'data:image/svg+xml;base64,' + btoa(unescape(encodeURIComponent(text)))
    await img.decode()
    const c = document.createElement('canvas'); c.width = px; c.height = px
    const g = c.getContext('2d')
    if (background) { g.fillStyle = background; g.fillRect(0, 0, px, px) }
    g.imageSmoothingQuality = 'high'
    g.drawImage(img, 0, 0, px, px)
    const d = g.getImageData(0, 0, px, px).data
    // unpremultiplied RGBA, as PNG stores it
    let s = ''; const chunkLen = 0x8000
    for (let i = 0; i < d.length; i += chunkLen) s += String.fromCharCode.apply(null, d.subarray(i, i + chunkLen))
    return btoa(s)
  }, { text, px, background })
  return Buffer.from(b64, 'base64')
}

if (want.includes('mac')) {
  if (process.platform !== 'darwin') console.warn('mac: iconutil exists on macOS only; skipped')
  else {
    const dir = join(mkdtempSync(join(tmpdir(), 'dw-icons-')), 'Deepwater.iconset')
    mkdirSync(dir, { recursive: true })
    for (const pt of [16, 32, 128, 256, 512]) for (const scale of [1, 2]) {
      const px = pt * scale
      writeFileSync(join(dir, `icon_${pt}x${pt}${scale === 2 ? '@2x' : ''}.png`), png(await render(svg, px), px, px))
    }
    execFileSync('iconutil', ['-c', 'icns', dir, '-o', join(icons, 'icon.icns')])
    rmSync(dirname(dir), { recursive: true, force: true })
    console.log('icon.icns')
  }
}

if (want.includes('win')) {
  const tile = svg.replace('viewBox="0 0 1024 1024"', 'viewBox="100 100 824 824"')
  const sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
  const pngs = []
  for (const px of sizes) pngs.push(png(await render(tile, px), px, px))
  // .ico: a 6-byte header, one 16-byte entry per image, then the PNG files themselves (read by Windows since Vista)
  const head = Buffer.alloc(6 + 16 * sizes.length)
  head.writeUInt16LE(0, 0); head.writeUInt16LE(1, 2); head.writeUInt16LE(sizes.length, 4)
  let offset = head.length
  sizes.forEach((px, i) => {
    const e = 6 + 16 * i
    head[e] = px >= 256 ? 0 : px; head[e + 1] = px >= 256 ? 0 : px   // 0 means 256
    head[e + 2] = 0; head[e + 3] = 0                                // no palette, reserved
    head.writeUInt16LE(1, e + 4); head.writeUInt16LE(32, e + 6)      // planes, bits per pixel
    head.writeUInt32LE(pngs[i].length, e + 8); head.writeUInt32LE(offset, e + 12)
    offset += pngs[i].length
  })
  writeFileSync(join(icons, 'icon.ico'), Buffer.concat([head, ...pngs]))
  for (const [name, px] of [['32x32.png', 32], ['64x64.png', 64], ['128x128.png', 128], ['128x128@2x.png', 256], ['icon.png', 512]])
    writeFileSync(join(icons, name), png(await render(tile, px), px, px))
  console.log('icon.ico + PNG sizes')
}

if (want.includes('ios')) {
  // the tile: square, to the corners; its hairline edge: gone
  const full = svg
    .replace(/<rect x="100" y="100" width="824" height="824" rx="[0-9.]+" fill="url\(#tile\)"\/>/, '<rect x="0" y="0" width="1024" height="1024" fill="url(#tile)"/>')
    .replace(/<rect x="101.5"[^>]*stroke-opacity[^>]*\/>/, '')
    .replace('viewBox="0 0 1024 1024"', 'viewBox="100 100 824 824"')
  const out = join(root, 'src-tauri/gen/apple/Assets.xcassets/AppIcon.appiconset')
  mkdirSync(out, { recursive: true })
  writeFileSync(join(out, 'AppIcon-1024.png'), png(await render(full, 1024, '#0a0702'), 1024, 1024, false))
  writeFileSync(join(out, 'Contents.json'), JSON.stringify({
    images: [{ filename: 'AppIcon-1024.png', idiom: 'universal', platform: 'ios', size: '1024x1024' }],
    info: { author: 'xcode', version: 1 },
  }, null, 2) + '\n')
  console.log('AppIcon-1024.png')
}
await browser.close()
