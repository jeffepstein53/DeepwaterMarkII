// The real window's self-test (DW_SELFTEST=1 with a test profile, or `Deepwater --selftest file.json`, started by the
// shell): what the browser bridge cannot check, then this platform's engines (the Qt app's app/SelfTest).
//   - the rpc command and a dw-event coming back, each plugin the pages use answering within the capabilities
//     (notification permission, webview zoom, the file system refusing a file nobody picked, a link opened in the
//     browser with DW_SELFTEST_OPEN=<url>), the macOS menu and the window as Rust saw them, the page asked for (--page)
//     built without an error, nothing blocked by the Content-Security-Policy;
//   - a two-page PDF written here (title "Deepwater selftest"), read back by Bank Research's PDF reader (pdf.js: pages,
//     title, page 1 rendered, its text), then the rendered page read by the on-device OCR the RBA / RBNZ pictures use
//     (Apple Vision on macOS, Windows' own OCR on Windows; none on Linux: reported as skipped).
// The report {ok, platform, checks: [{name, ok, detail}], …} goes to the --selftest file (else
// <profile>/data/selftest.json) through app.selftest.report, then the app quits by its normal exit, which must kill
// the child it started (DW_SELFTEST_CHILD: its pid, to check); --selftest exits 1 when a check failed.
import { call, inTauri, on, openWebLink, readPickedFile, writePickedFile } from '../core/ipc'
import { hook } from '../core/page'

type Check = { name: string; ok: boolean; detail?: unknown; skipped?: boolean }
const checks: Check[] = []
async function check(name: string, f: () => Promise<unknown>): Promise<Check> {
  let c: Check
  try { c = { name, ok: true, detail: await f() } } catch (e) { c = { name, ok: false, detail: String((e as Error)?.message ?? e) } }
  checks.push(c)
  return c
}
/** The policy is in force: a picture from a host img-src does not list is blocked (an .invalid host: no request). */
function cspInForce(): Promise<boolean> {
  return new Promise((res) => {
    const done = (ok: boolean) => { clearTimeout(t); document.removeEventListener('securitypolicyviolation', f); res(ok) }
    const f = (e: SecurityPolicyViolationEvent) => { if (e.blockedURI.startsWith(CSP_PROBE)) done(true) }
    const t = setTimeout(() => done(false), 3000)
    document.addEventListener('securitypolicyviolation', f)
    new Image().src = CSP_PROBE + 'deepwater.png'
  })
}
function add(name: string, ok: boolean, detail: unknown, skipped = false) { checks.push(skipped ? { name, ok, detail, skipped } : { name, ok, detail }) }

// What the Content-Security-Policy (tauri.conf.json app.security.csp) blocked since the window opened (this module loads
// with the shell): logged as it happens, and the self-test's "csp" check fails on any of it.
const cspBlocked: string[] = []
const CSP_PROBE = 'https://csp-probe.invalid/'
if (typeof document !== 'undefined') document.addEventListener('securitypolicyviolation', (e) => {
  if (e.blockedURI.startsWith(CSP_PROBE)) return
  const what = `${e.effectiveDirective || e.violatedDirective} ${e.blockedURI || 'inline'}${e.sourceFile ? ` (${e.sourceFile}:${e.lineNumber})` : ''}`
  console.warn('[csp] blocked', what)
  if (cspBlocked.length < 20) cspBlocked.push(what)
})

/** A two-page A4 PDF (Helvetica-Bold 40 pt) written by hand: the test needs no file of its own. */
export function selftestPdf(): Uint8Array {
  const page = (contents: number) =>
    `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 7 0 R >> >> /Contents ${contents} 0 R >>`
  const text = (s: string) => { const c = `BT /F1 40 Tf 60 740 Td (${s}) Tj ET`; return `<< /Length ${c.length} >>\nstream\n${c}\nendstream` }
  const objs = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>',
    page(4), text('DEEPWATER SELFTEST'), page(6), text('PAGE TWO'),
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>',
    '<< /Title (Deepwater selftest) /Producer (Deepwater) >>',
  ]
  let out = '%PDF-1.4\n'
  const offsets: number[] = []
  objs.forEach((o, i) => { offsets.push(out.length); out += `${i + 1} 0 obj\n${o}\nendobj\n` })
  const xref = out.length
  out += `xref\n0 ${objs.length + 1}\n0000000000 65535 f \n` + offsets.map((o) => `${String(o).padStart(10, '0')} 00000 n \n`).join('')
  out += `trailer\n<< /Size ${objs.length + 1} /Root 1 0 R /Info 8 0 R >>\nstartxref\n${xref}\n%%EOF\n`
  return new TextEncoder().encode(out)
}

async function engines(os: string) {
  const bytes = selftestPdf()
  add('pdf.write', bytes.length > 0, `${bytes.length} bytes`)
  const pdfjs = await import('pdfjs-dist/legacy/build/pdf.mjs')   // the build the PDF viewer uses (PdfPanel)
  const worker = (await import('pdfjs-dist/legacy/build/pdf.worker.min.mjs?url')).default
  if (!pdfjs.GlobalWorkerOptions.workerSrc) pdfjs.GlobalWorkerOptions.workerSrc = worker
  let png: Uint8Array | null = null
  try {
    const doc = await pdfjs.getDocument({ data: bytes.slice() }).promise
    const md = await doc.getMetadata().catch(() => null)
    const title = String((md?.info as any)?.Title ?? '')
    const p1 = await doc.getPage(1)
    const v1 = p1.getViewport({ scale: 1 })
    add('pdf.info', doc.numPages === 2 && title === 'Deepwater selftest', `${doc.numPages} pages, title "${title}", page 1 ${Math.round(v1.width)} x ${Math.round(v1.height)} pt`)
    const vp = p1.getViewport({ scale: 1.5 })
    const c = document.createElement('canvas')
    c.width = Math.ceil(vp.width); c.height = Math.ceil(vp.height)
    const g = c.getContext('2d')!
    g.fillStyle = '#fff'; g.fillRect(0, 0, c.width, c.height)
    await p1.render({ canvasContext: g, canvas: c, viewport: vp } as any).promise
    const px = g.getImageData(0, 0, c.width, c.height).data
    let dark = 0
    for (let y = 0; y < c.height; y += 2) for (let x = 0; x < c.width; x += 2) {
      const i = (y * c.width + x) * 4
      if (0.299 * px[i] + 0.587 * px[i + 1] + 0.114 * px[i + 2] < 96) dark++
    }
    add('pdf.render', dark > 200, `${c.width} x ${c.height} px, ${dark} dark samples`)
    const tc = await p1.getTextContent()
    const text = tc.items.map((it: any) => it.str ?? '').join(' ')
    add('pdf.text', text.includes('SELFTEST'), text.replace(/\s+/g, ' ').trim().slice(0, 80))
    const blob = await new Promise<Blob | null>((res) => c.toBlob(res, 'image/png'))
    if (blob) png = new Uint8Array(await blob.arrayBuffer())
    await doc.cleanup()
  } catch (e) { add('pdf.info', false, String((e as Error)?.message ?? e)) }
  // the OCR (dw-economy ocr) on the rendered page
  try {
    const r = await call<{ available: boolean; lines: { text: string; x: number; y: number; w: number; h: number }[] }>('app.selftest.ocr', { png: Array.from(png ?? []) })
    const read = r.lines.map((l) => l.text)
    const found = read.some((t) => /selftest/i.test(t))
    const boxes = r.lines.length > 0 && r.lines.every((l) => l.x >= -0.01 && l.x + l.w <= 1.01 && l.y >= -0.01 && l.y + l.h <= 1.01 && l.h > 0)
    if (!r.available && os === 'linux') add('ocr', true, 'no on-device OCR on Linux (the pictures are skipped there)', true)
    else add('ocr', found && boxes, read.join(' | ').slice(0, 120) || (r.available ? 'nothing read' : 'no OCR in this build'))
  } catch (e) { add('ocr', false, String((e as Error)?.message ?? e)) }
}

export async function runSelfTest() {
  if (!inTauri || !hook('DW_SELFTEST')) return
  // DW_SELFTEST_DELAY=<ms>: the page left to load longer first (its pictures, players and workers meet the CSP)
  const delay = Number(hook('DW_SELFTEST_DELAY'))
  if (delay > 0) await new Promise((res) => setTimeout(res, delay))
  checks.length = 0
  const r: Record<string, unknown> = { at: new Date().toISOString(), userAgent: navigator.userAgent }
  const rpc = await check('rpc', () => call<Record<string, string>>('app.env'))
  const env = (rpc.ok ? rpc.detail : {}) as Record<string, string>
  const info = await call<{ os: string; version: string }>('app.info').catch(() => ({ os: '', version: '' }))
  r.platform = `${info.os} ${navigator.platform}`.trim()
  r.version = info.version
  await check('event', () => new Promise((res, rej) => {
    const nonce = Math.random().toString(36).slice(2)
    const timer = setTimeout(() => { off(); rej(new Error('no dw-event within 5 s')) }, 5000)
    const off = on<{ nonce: string }>('app.selftest', (p) => { if (p.nonce === nonce) { clearTimeout(timer); off(); res(nonce) } })
    call('app.selftest.ping', { nonce }).catch(rej)
  }))
  await check('notification', async () => (await import('@tauri-apps/plugin-notification')).isPermissionGranted())
  await check('zoom', async () => { const { getCurrentWebview } = await import('@tauri-apps/api/webview'); await getCurrentWebview().setZoom(1); return 1 })
  // the page has no file system plugin permission, and the app's write_picked / read_picked reach only the files the
  // user picked in a dialog: a file nobody picked is refused by all three
  await check('fs', async () => {
    const { tempDir, join } = await import('@tauri-apps/api/path')
    const f = await join(await tempDir(), `deepwater-selftest-${Date.now()}.txt`)
    const ok = () => true, no = () => false
    if (await (await import('@tauri-apps/plugin-fs')).writeTextFile(f, 'x').then(ok, no)) throw new Error(`${f} written by plugin-fs: the page can write a file nobody picked`)
    if (await writePickedFile(f, 'x').then(ok, no)) throw new Error(`${f} written by write_picked: the page can write a file nobody picked`)
    if (await readPickedFile(f).then(ok, no)) throw new Error(`${f} read by read_picked: the page can read a file nobody picked`)
    // a file picked in a dialog (the app adds one to the scope for the self-test, as the dialog does): written and read back
    const picked = hook('DW_SELFTEST_PICKED')
    if (!picked) return `refused ${f}`
    const text = `Deepwater picked ${Date.now()} é€`
    await writePickedFile(picked, text)
    const back = new TextDecoder().decode(await readPickedFile(picked))
    if (back !== text) throw new Error(`${picked}: read back ${JSON.stringify(back)}, wrote ${JSON.stringify(text)}`)
    return `refused ${f}; wrote and read back ${picked}`
  })
  const url = hook('DW_SELFTEST_OPEN')
  if (url) await check('openWebLink', () => openWebLink(url))
  await check('methods', async () => { const n = (await call<string[]>('rpc.methods')).length; if (n < 50) throw new Error(`${n} methods`); return n })
  // the page shown (--page): built, and not the error boundary's text
  await check('page', async () => {
    const el = document.querySelector<HTMLElement>('.dw-page:not([hidden])')
    if (!el) throw new Error('no page shown')
    if (el.querySelector('[data-error]')) throw new Error(`${el.dataset.page}: ${el.textContent?.slice(0, 200)}`)
    return `${el.dataset.page} ${el.clientWidth}x${el.clientHeight}, ${el.querySelectorAll('*').length} elements`
  })
  await engines(info.os)
  const enforced = await cspInForce()
  add('csp', enforced && cspBlocked.length === 0, !enforced ? 'no Content-Security-Policy in force' : cspBlocked.length ? cspBlocked.join(' | ') : 'in force, nothing blocked')
  r.menuItems = env.DW_SELFTEST_MENU ?? null
  r.window = env.DW_SELFTEST_WINDOW ?? null
  r.childPid = env.DW_SELFTEST_CHILD ?? null
  // the on-device EN→FR translator (macOS: the dw-translate helper; iOS: the Swift library inside the app): one headline
  // (up to 20 s), then its state (MissingPack where the French pack is not downloaded). Reported, not a check: a build
  // machine without the French pack is not a failure
  r.translate = await Promise.race([call<string[]>('translate.texts', { texts: ['The Fed holds rates'], lang: 'fr' }), new Promise((res) => setTimeout(() => res(null), 20_000))])
    .then(async (out) => ({ out, state: await call('translate.state') }), (e) => ({ error: String((e as Error)?.message ?? e) }))
  r.touch = { maxTouchPoints: navigator.maxTouchPoints, inner: `${innerWidth}x${innerHeight}` }
  r.checks = checks
  r.ok = checks.every((c) => c.ok)
  // the earlier report's fields, for tools that read them
  for (const c of checks) r[c.name] = { ok: c.ok, detail: c.detail }
  for (const c of checks) console.info(`[selftest] ${c.ok ? 'ok  ' : 'FAIL'} ${c.name}: ${String(c.detail ?? '')}`)
  await call('app.selftest.report', r)
}
