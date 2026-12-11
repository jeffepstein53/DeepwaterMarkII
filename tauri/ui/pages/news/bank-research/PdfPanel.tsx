// The PDF viewer of Bank Research (Qt PdfPanel): note header (category · date, bank, title), ⤓ PDF / ⧉ SOURCE / ×,
// a toolbar laid out like a browser's PDF viewer (≡ thumbnails · title | page n / N, zoom − / +, fit, rotate | save,
// print, ⋮ more) and the pages, rendered with pdf.js from research.pdfData (base64). Only the pages in view (± half a
// screen) are rendered, at the current zoom; Ctrl + wheel zooms.
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import type * as Pdfjs from 'pdfjs-dist'
import type { PDFDocumentProxy } from 'pdfjs-dist'
// pdf.js's legacy build: the modern one calls APIs WebKit has only since Safari 26 (Map.getOrInsertComputed,
// Math.sumPrecise…), so no page rendered on iOS 18 nor macOS with Safari 18; the legacy one carries their polyfills
import workerUrl from 'pdfjs-dist/legacy/build/pdf.worker.min.mjs?url'
import { call, inTauri, openPath, openWebLink, writePickedFile } from '../../../core/ipc'
import { hook, useInterval } from '../../../core/page'
import { isDefault, roles, map, useThemeRevision } from '../../../core/theme'
import { research, typeLabel, type Bank, type Note } from '../../../api/banks'
import { PopupMenu, type MenuItem } from '../../positioning/kit/kit'
import { Canvas, Painted, useWidget, useSize } from '../kit/painted'
import { M, rgba, mono, cond, disp, W, textIn, textAt, tw, elide, qdate } from '../kit/qt'
import { look, drawLogo } from './look'
import { tb } from './columns'

// pdf.js (~440 KB) is loaded when the first note is opened, not with the page
let pdfjsLoad: Promise<typeof Pdfjs> | null = null
const loadPdfjs = () => (pdfjsLoad ??= import('pdfjs-dist/legacy/build/pdf.mjs').then((m) => { m.GlobalWorkerOptions.workerSrc = workerUrl; return m }, (e) => { pdfjsLoad = null; throw e }))
const PT2PX = 96 / 72
/** iOS / iPadOS (an iPad's webview says Mac, but has a touch screen) */
const isIOS = inTauri && (/iPhone|iPad/.test(navigator.userAgent) || (/Mac/.test(navigator.platform) && navigator.maxTouchPoints > 1))
const GAP = 10
const MAX_PAGE_PIXELS = 20e6

// ================================================================================================ header (painted)
class PdfHead extends Painted {
  note: Note | null = null
  bank: Bank | undefined
  cursor = true
  buttonsX = 0
  paint(g: CanvasRenderingContext2D, Wd: number) {
    const n = this.note
    if (!n) return
    const meta = `${typeLabel(n.type)} · ${n.published ? qdate(n.published, 'dd MMM yyyy, HH:mm').toUpperCase() : ''}`
    const f1 = mono(10, W.Normal, 3)
    const metaE = elide(g, meta, f1, this.buttonsX - 14 - 24)
    textAt(g, metaE, 14, 22, f1, M('#585750'))
    if (this.cursor) { g.fillStyle = M('#f7e8a6'); g.fillRect(14 + tw(g, metaE, f1) + 4, 12, 7, 13) }
    drawLogo(g, this.bank, 14, 32, 22)
    const f2 = disp(14, W.Bold, 0.8)
    const bn = this.bank ? this.bank.shortName : n.bankId.toUpperCase()
    textAt(g, bn, 44, 49, f2, look.white())
    const tx = 44 + tw(g, bn, f2) + 10, f3 = cond(18, W.DemiBold)
    textIn(g, elide(g, n.title, f3, Wd - tx - 16), tx, 32, Wd - tx - 16, 24, f3, look.white())
  }
}

// ================================================================================================ toolbar glyphs
function Glyph({ kind }: { kind: string }) {
  const p = { stroke: 'currentColor', strokeWidth: 1.7, fill: 'none', strokeLinecap: 'round' as const, strokeLinejoin: 'round' as const }
  return (
    <svg width="20" height="20" viewBox="0 0 20 20">
      {kind === 'menu' ? <path d="M3 5H17M3 10H17M3 15H17" {...p} /> : null}
      {kind === 'minus' ? <path d="M4 10H16" {...p} /> : null}
      {kind === 'plus' ? <path d="M4 10H16M10 4V16" {...p} /> : null}
      {kind === 'fit' ? <><rect x="5" y="2.5" width="10" height="15" rx="1.5" {...p} /><path d="M10 6V8.5M10 11.5V14" {...p} /></> : null}
      {kind === 'rotate' ? <><path d="M8.95 4.09A6 6 0 1 0 15.9 8.9" {...p} /><path d="M8.2 4.2L5.5 2.5M8.2 4.2L6.5 6.8" {...p} /><rect x="8.5" y="8.5" width="3" height="3" {...p} /></> : null}
      {kind === 'download' ? <path d="M10 3V13M6 9L10 13L14 9M4 17H16" {...p} /> : null}
      {kind === 'print' ? <><rect x="6" y="3" width="8" height="4" {...p} /><rect x="3" y="7" width="14" height="7" rx="1.5" {...p} /><rect x="6" y="11.5" width="8" height="5.5" {...p} /></> : null}
      {kind === 'more' ? <><circle cx="10" cy="4.5" r="1.6" fill="currentColor" /><circle cx="10" cy="10" r="1.6" fill="currentColor" /><circle cx="10" cy="15.5" r="1.6" fill="currentColor" /></> : null}
    </svg>
  )
}
function ToolBtn({ kind, tip, onClick, checked, style }: { kind: string; tip: string; onClick: (e: React.MouseEvent) => void; checked?: boolean; style?: React.CSSProperties }) {
  return <button className={`nw-tool${checked ? ' on' : ''}`} title={tip} onClick={onClick} style={{ color: map('#f1f1f1'), '--th': map('#5f5f5f'), ...style } as React.CSSProperties}><Glyph kind={kind} /></button>
}

function b64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64)
  const out = new Uint8Array(bin.length)
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i)
  return out
}
function fileName(url: string) { try { const n = decodeURIComponent(new URL(url).pathname.split('/').pop() || 'note'); return /\.pdf$/i.test(n) ? n : n + '.pdf' } catch { return 'note.pdf' } }

// ================================================================================================ the panel
export function PdfPanel({ note, bank, onClose, scrollHook }: { note: Note; bank: Bank | undefined; onClose: () => void; scrollHook?: number }) {
  useThemeRevision()
  const [root, Wd] = useSize<HTMLDivElement>()
  const head = useWidget(() => new PdfHead())
  const [doc, setDoc] = useState<PDFDocumentProxy | null>(null)
  const [sizes, setSizes] = useState<[number, number][]>([])
  const [msg, setMsg] = useState('')
  const [docTitle, setDocTitle] = useState('')
  const [bytes, setBytes] = useState(0)
  const [zoom, setZoom] = useState(1)
  const [fit, setFit] = useState(true)
  const [rot, setRot] = useState(0)
  const [thumbs, setThumbs] = useState(false)
  const [cur, setCur] = useState(0)
  const [pageEdit, setPageEdit] = useState('')
  const [editing, setEditing] = useState(false)
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null)
  const [cursorOn, setCursorOn] = useState(true)
  const [view, setView] = useState({ w: 0, h: 0, top: 0 })
  const scrollRef = useRef<HTMLDivElement>(null)
  const canvases = useRef(new Map<number, HTMLCanvasElement>())
  const rendered = useRef(new Map<number, number>())
  const pending = useRef(new Set<number>())
  const gen = useRef(0)
  const dataRef = useRef<Uint8Array | null>(null)
  const headBtns = useRef<HTMLDivElement>(null)
  head.note = note; head.bank = bank; head.cursor = cursorOn
  useInterval(() => setCursorOn((c) => !c), 530)   // only while the page is visible (a hidden page kept re-rendering)
  useEffect(() => { head.update() })

  // load the note's PDF
  useEffect(() => {
    let dead = false
    let task: ReturnType<typeof Pdfjs.getDocument> | null = null
    setDoc(null); setSizes([]); setRot(0); setFit(true); setThumbs(false); setCur(0); setBytes(0); dataRef.current = null
    rendered.current.clear(); pending.current.clear(); gen.current++
    setDocTitle(note.type === 'FORECASTS' ? tb('Monthly Forecasts') : (() => { const l = typeLabel(note.type); return l.slice(0, 1) + l.slice(1).toLowerCase() })())
    if (!note.pdfUrl) { setMsg(tb("THIS NOTE HAS NO PDF · USE SOURCE TO OPEN IT ON THE BANK'S SITE")); return }
    let host = ''
    try { host = new URL(note.pdfUrl).host.toUpperCase() } catch { /* empty */ }
    setMsg(tb('DOWNLOADING THE PDF FROM %1', host))
    const lib = loadPdfjs()
    lib.catch(() => {})
    research.pdfData(note.id).then(async (b64) => {
      if (dead) return
      const data = b64ToBytes(b64)
      dataRef.current = data.slice()
      setBytes(data.length)
      try {
        const pdfjs = await lib
        if (dead) return
        task = pdfjs.getDocument({ data })
        const d = await task.promise
        if (dead) { task.destroy(); return }
        const s: [number, number][] = []
        for (let i = 1; i <= d.numPages; i++) { const p = await d.getPage(i); const v = p.getViewport({ scale: 1 }); s.push([v.width, v.height]) }
        if (dead) return
        try { const md = await d.getMetadata(); const tt = ((md?.info as any)?.Title ?? '').trim(); if (tt && tt.length < 40) setDocTitle(tt) } catch { /* no metadata */ }
        setSizes(s); setDoc(d); setMsg('')
      } catch { setMsg(tb('THIS FILE IS NOT A READABLE PDF')) }
    }).catch((e) => { if (!dead) setMsg(tb('PDF UNAVAILABLE · %1', String(e?.message ?? e).toUpperCase())) })
    return () => { dead = true; task?.destroy() }
  }, [note])

  // geometry
  const pageSize = useCallback((i: number): [number, number] => { const s = sizes[i] ?? [595, 842]; return rot % 180 ? [s[1], s[0]] : s }, [sizes, rot])
  const maxW = sizes.reduce((m, _s, i) => Math.max(m, pageSize(i)[0]), 1)
  const scale = fit ? Math.max(0.1, Math.min(view.w, 1150) / maxW) : zoom * PT2PX
  const shownZoom = scale / PT2PX
  const tops: number[] = []
  let total = 0
  for (let i = 0; i < sizes.length; i++) { tops.push(total); total += pageSize(i)[1] * scale + GAP }
  const contentW = Math.max(view.w, maxW * scale)
  const currentPage = useCallback((top: number) => { let c = 0; for (let i = 0; i < tops.length; i++) if (tops[i] <= top + 40) c = i; return c }, [tops])

  const onScroll = () => { const el = scrollRef.current; if (el) setView({ w: el.clientWidth, h: el.clientHeight, top: el.scrollTop }) }
  useLayoutEffect(() => {
    const el = scrollRef.current
    if (!el) return
    const ro = new ResizeObserver(onScroll)
    ro.observe(el); onScroll()
    return () => ro.disconnect()
  }, [doc, msg])
  useEffect(() => { setCur(currentPage(view.top)) }, [view.top, currentPage])
  // test hook: DW_BANKRES_PRINT=1 prints the opened PDF once it is loaded (iOS: the system print sheet)
  useEffect(() => { if (doc && hook('DW_BANKRES_PRINT') === '1') setTimeout(() => printPdf(), 1500) }, [doc])
  useEffect(() => { if (scrollHook != null && doc) setTimeout(() => { if (scrollRef.current) scrollRef.current.scrollTop = scrollHook }, 2500) }, [scrollHook, doc])

  // render the pages in view (± half a screen), at the current scale; far pages are dropped
  const renderTimer = useRef(0)
  useEffect(() => {
    if (!doc) return
    clearTimeout(renderTimer.current)
    renderTimer.current = window.setTimeout(() => {
      const y0 = view.top, y1 = y0 + view.h
      const dpr = window.devicePixelRatio || 1
      const g0 = gen.current
      for (let i = 0; i < sizes.length; i++) {
        const [pw, ph] = pageSize(i)
        const top = tops[i], bot = top + ph * scale
        const want = bot >= y0 - view.h / 2 && top <= y1 + view.h / 2
        const c = canvases.current.get(i)
        if (!c) continue
        if (!want) {
          if (Math.abs(i - cur) > 2 && rendered.current.has(i)) { c.width = 0; c.height = 0; rendered.current.delete(i) }
          continue
        }
        let rs = scale * dpr
        const px = pw * rs * ph * rs
        if (px > MAX_PAGE_PIXELS) rs *= Math.sqrt(MAX_PAGE_PIXELS / px)
        const key = rs * 1000 + rot
        if (rendered.current.get(i) === key || pending.current.has(i)) continue
        pending.current.add(i)
        doc.getPage(i + 1).then((p) => {
          const vp = p.getViewport({ scale: rs, rotation: (p.rotate + rot) % 360 })
          const off = document.createElement('canvas')
          off.width = Math.ceil(vp.width); off.height = Math.ceil(vp.height)
          return p.render({ canvasContext: off.getContext('2d')!, canvas: off, viewport: vp } as any).promise.then(() => {
            pending.current.delete(i)
            if (g0 !== gen.current) return
            const cc = canvases.current.get(i)
            if (!cc) return
            cc.width = off.width; cc.height = off.height
            cc.getContext('2d')!.drawImage(off, 0, 0)
            rendered.current.set(i, key)
          })
        }).catch(() => pending.current.delete(i))
      }
    }, 150)
  }, [doc, sizes, scale, rot, view, tops, pageSize, cur])
  useEffect(() => { gen.current++; pending.current.clear(); rendered.current.clear() }, [rot])

  const goToPage = (i: number) => { if (i >= 0 && i < tops.length && scrollRef.current) scrollRef.current.scrollTop = tops[i] }
  const applyZoom = (z: number) => {
    const el = scrollRef.current
    const frac = el && el.scrollHeight > el.clientHeight ? el.scrollTop / (el.scrollHeight - el.clientHeight) : 0
    setFit(false); setZoom(Math.max(0.25, Math.min(4, z)))
    requestAnimationFrame(() => { const e2 = scrollRef.current; if (e2) e2.scrollTop = frac * (e2.scrollHeight - e2.clientHeight) })
  }
  const onWheel = (e: React.WheelEvent) => { if (e.ctrlKey) { e.preventDefault(); applyZoom(shownZoom * (e.deltaY < 0 ? 1.1 : 1 / 1.1)) } }

  // ------------------------------------------------------------------------------------------------ actions
  const savePdf = async () => {
    if (!dataRef.current) return
    const name = fileName(note.pdfUrl)
    // iOS: no save dialog writes where the user chose; the system viewer's Share › Save to Files does
    if (isIOS) { research.preview(note.id).catch((e) => console.error('[pdf] save', e)); return }
    if (inTauri) {
      try {
        const { save, message } = await import('@tauri-apps/plugin-dialog')
        const android = /Android/.test(navigator.userAgent)
        let defaultPath = name
        if (!android) try { const { downloadDir, join } = await import('@tauri-apps/api/path'); defaultPath = await join(await downloadDir(), name) } catch { /* no downloads folder */ }
        const dest = await save({ title: tb('Save PDF'), defaultPath, filters: [{ name: 'PDF', extensions: ['pdf'] }] })
        if (!dest) return
        try {
          // Android's picker gives a content:// URI: written by the app's write_picked (no path names the file)
          if (/^content:\/\//.test(dest)) await writePickedFile(dest, dataRef.current)
          else await research.savePdf(note.id, dest)
        }
        catch { await message(tb('The PDF could not be saved to %1.', dest), { title: tb('Save PDF'), kind: 'warning' }) }
      } catch (e) { console.error('[pdf] save', e) }
      return
    }
    const url = URL.createObjectURL(new Blob([dataRef.current as BlobPart], { type: 'application/pdf' }))
    const a = document.createElement('a'); a.href = url; a.download = name; a.click()
    setTimeout(() => URL.revokeObjectURL(url), 5000)
  }
  // print: the pages rendered to images in a print-only layer of this window (the webview's own print)
  const printPdf = async () => {
    if (!doc) return
    // iOS: the webview's print does nothing there; the system print sheet (AirPrint, Save to Files), as the Qt app
    if (isIOS) { research.print(note.id).catch((e) => console.error('[pdf] print', e)); return }
    // Android: window.print() does nothing in its webview; the system print dialog takes the PDF file itself (a
    // printer, or Save as PDF), as the Qt app's print sheet on iOS (src/banks/Pdf.mm)
    if (inTauri && /Android/.test(navigator.userAgent)) {
      try {
        const r = await research.fetchPdf(note.id)
        if (r.file) await call('platform.printPdf', { path: r.file, name: fileName(note.pdfUrl) })
      } catch (e) { console.error('[pdf] print', e) }
      return
    }
    const layer = document.createElement('div')
    layer.id = 'nw-print'
    for (let i = 1; i <= doc.numPages; i++) {
      const p = await doc.getPage(i)
      const vp = p.getViewport({ scale: 2, rotation: (p.rotate + rot) % 360 })
      const c = document.createElement('canvas')
      c.width = Math.ceil(vp.width); c.height = Math.ceil(vp.height)
      await p.render({ canvasContext: c.getContext('2d')!, canvas: c, viewport: vp } as any).promise
      const img = document.createElement('img')
      img.src = c.toDataURL('image/png')
      layer.appendChild(img)
    }
    document.body.appendChild(layer)
    document.documentElement.classList.add('nw-printing')
    const done = () => { document.documentElement.classList.remove('nw-printing'); layer.remove(); window.removeEventListener('afterprint', done) }
    window.addEventListener('afterprint', done)
    await Promise.all([...layer.querySelectorAll('img')].map((im) => (im as HTMLImageElement).decode().catch(() => {})))
    window.print()
    setTimeout(done, 60_000)
  }
  const openDefault = async () => {
    try {
      if (isIOS) { await research.preview(note.id); return }   // iOS: the system viewer (no path can be opened there)
      const r = await research.fetchPdf(note.id); if (r.file) await openPath(r.file)
    } catch (e) { console.error('[pdf] open', e) }
  }
  const moreItems = (): MenuItem[] => [
    { label: tb('Save a copy…'), onPick: savePdf },
    { label: tb('Print…'), onPick: printPdf },
    { label: '', separator: true },
    { label: tb('Open in the default PDF viewer'), disabled: !doc, onPick: openDefault },
    { label: tb('Copy the PDF link'), onPick: () => { navigator.clipboard?.writeText(note.pdfUrl).catch(() => {}) } },
    { label: tb("Open the note on the bank's website"), onPick: () => openWebLink(note.url) },
    { label: '', separator: true },
    { label: tb('Document: %1 pages · %2 KB', doc?.numPages ?? 0, Math.floor(bytes / 1024)), disabled: true },
  ]

  // ------------------------------------------------------------------------------------------------ layout
  const narrow = Wd < 660, tiny = Wd < 520
  const [btnW, setBtnW] = useState(160)
  useLayoutEffect(() => { if (headBtns.current) setBtnW(headBtns.current.offsetWidth) })
  head.buttonsX = Wd - btnW - 12
  const n = sizes.length
  const pageText = editing ? pageEdit : n ? String(cur + 1) : ''
  const toolbarBg = isDefault() ? look.pdfToolbar() : roles().hover
  const thumbTops: number[] = []
  { let y = 16; for (let i = 0; i < n; i++) { thumbTops.push(y); const s = sizes[i]; y += (120 * s[1]) / Math.max(1, s[0]) + 34 } }
  return (
    <div ref={root} className="nw-pdf" style={{ background: look.panelBg(), borderColor: look.panelBorder() }}>
      <Canvas widget={head} style={{ position: 'absolute', left: 0, top: 0, width: '100%', height: 64 }} />
      <div ref={headBtns} className="nw-pdf-headbtns" style={{ '--bt': look.btnText(), '--bb': look.btnBorder(), '--hv': M('#e8e2c8'), '--hb': M('#5a5440'), '--x': M('#f5f2eb') } as React.CSSProperties}>
        <button title={tb('Save a copy of the PDF')} onClick={savePdf}>{tb('⤓ PDF')}</button>
        <button title={tb("Open the note on the bank's website")} onClick={() => note.url && openWebLink(note.url)}>{tb('⧉ SOURCE')}</button>
        <button className="x" title={tb('Close (Esc)')} onClick={onClose}>×</button>
      </div>
      <div className="nw-pdf-toolbar" style={{ background: toolbarBg, color: map('#f1f1f1') }}>
        <div className="l">
          <ToolBtn kind="menu" tip={tb('Pages')} checked={thumbs} onClick={() => setThumbs((v) => !v)} />
          {!tiny ? <span className="title" style={{ color: look.pdfText() }}>{docTitle}</span> : null}
        </div>
        <div className="m">
          <input className="nw-pdf-page" value={pageText} style={{ background: M('#262a29'), color: map('#f1f1f1') }}
            onFocus={() => { setEditing(true); setPageEdit(n ? String(cur + 1) : '') }} onBlur={() => setEditing(false)}
            onChange={(e) => setPageEdit(e.target.value.replace(/\D/g, '').slice(0, 4))}
            onKeyDown={(e) => { if (e.key === 'Enter') { goToPage(+pageEdit - 1); (e.target as HTMLInputElement).blur() } }} />
          <span className="cnt" style={{ marginLeft: 6 }}>{n ? `/  ${n}` : ''}</span>
          <i className="sep" style={{ marginLeft: 16, marginRight: 8, background: M('#8a8a8a') }} />
          <ToolBtn kind="minus" tip={tb('Zoom out')} onClick={() => applyZoom(shownZoom / 1.1)} />
          <span className="zoom" style={{ background: M('#262a29') }}>{n ? `${Math.round(shownZoom * 100)}%` : ''}</span>
          <ToolBtn kind="plus" tip={tb('Zoom in')} onClick={() => applyZoom(shownZoom * 1.1)} />
          {!narrow ? <>
            <i className="sep" style={{ marginLeft: 8, marginRight: 8, background: M('#8a8a8a') }} />
            <ToolBtn kind="fit" tip={tb('Fit to width')} onClick={() => setFit(true)} />
            <ToolBtn kind="rotate" tip={tb('Rotate counter-clockwise')} onClick={() => setRot((r) => (r + 90) % 360)} />
          </> : null}
        </div>
        <div className="r">
          {!narrow ? <>
            <ToolBtn kind="download" tip={tb('Save a copy')} onClick={savePdf} />
            <ToolBtn kind="print" tip={tb('Print')} onClick={printPdf} />
          </> : null}
          <ToolBtn kind="more" tip={tb('More')} onClick={(e) => { const r = (e.currentTarget as HTMLElement).getBoundingClientRect(); setMenu({ x: r.left, y: r.bottom }) }} />
        </div>
      </div>
      <div className="nw-pdf-body">
        {thumbs ? (
          <div className="nw-scroll nw-pdf-thumbs" style={{ background: M('#3b3b3b') }}>
            <div style={{ position: 'relative', height: n ? thumbTops[n - 1] + (120 * sizes[n - 1][1]) / Math.max(1, sizes[n - 1][0]) + 34 : 100 }}>
              {sizes.slice(0, 60).map((s, i) => <Thumb key={`${note.id}-${i}`} doc={doc} i={i} top={thumbTops[i]} h={(120 * s[1]) / Math.max(1, s[0])} current={i === cur} onPick={() => { goToPage(i); setCur(i) }} />)}
            </div>
          </div>
        ) : null}
        <div ref={scrollRef} className="nw-pdf-view" style={{ background: look.pdfGutter() }} onScroll={onScroll} onWheel={onWheel} tabIndex={0}>
          {msg || !doc ? (
            <div className="nw-pdf-msg" style={{ color: M('#9a9a96') }}>{msg || tb('LOADING')}</div>
          ) : (
            <div style={{ position: 'relative', width: contentW, height: total }}>
              {sizes.map((_s, i) => {
                const [pw, ph] = pageSize(i)
                const w = pw * scale, h = ph * scale
                const x = Math.max(0, (contentW - w) / 2)
                return (
                  <div key={`${note.id}-${i}`} className="nw-pdf-page-box" style={{ left: x, top: tops[i], width: w, height: h, boxShadow: `0 2px 0 ${rgba(0, 0, 0, 70)}` }}>
                    <canvas ref={(c) => { if (c) canvases.current.set(i, c); else canvases.current.delete(i) }} style={{ width: '100%', height: '100%', display: 'block' }} />
                  </div>
                )
              })}
            </div>
          )}
        </div>
      </div>
      {menu ? <PopupMenu x={menu.x} y={menu.y} items={moreItems()} onClose={() => setMenu(null)} /> : null}
    </div>
  )
}

function Thumb({ doc, i, top, h, current, onPick }: { doc: PDFDocumentProxy | null; i: number; top: number; h: number; current: boolean; onPick: () => void }) {
  const ref = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    if (!doc) return
    let dead = false
    doc.getPage(i + 1).then((p) => {
      const v0 = p.getViewport({ scale: 1 })
      const dpr = window.devicePixelRatio || 1
      const vp = p.getViewport({ scale: (120 / v0.width) * dpr })
      const c = ref.current
      if (!c || dead) return
      c.width = Math.ceil(vp.width); c.height = Math.ceil(vp.height)
      return p.render({ canvasContext: c.getContext('2d')!, canvas: c, viewport: vp } as any).promise
    }).catch(() => {})
    return () => { dead = true }
  }, [doc, i])
  return (
    <div className="nw-thumb" style={{ top, height: h + 22 }} onClick={onPick}>
      {current ? <div style={{ position: 'absolute', left: -4, top: -4, width: 128, height: h + 8, borderRadius: 3, background: M('#8ab4f8') }} /> : null}
      <canvas ref={ref} style={{ position: 'absolute', left: 0, top: 0, width: 120, height: h, background: '#ffffff' }} />
      <div style={{ position: 'absolute', left: 0, top: h + 6, width: 120, textAlign: 'center', font: '12px var(--sans)', color: M('#e8eaed') }}>{i + 1}</div>
    </div>
  )
}
