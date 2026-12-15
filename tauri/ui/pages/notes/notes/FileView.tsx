// An attached file of a note (api/notes.ts FileBlock, stored by crates/dw-account/src/notes.rs):
//   - an image, as wide as `w` (thousandths of the note's width; the handle at its bottom right corner changes it, the
//     height follows): a click shows it whole over the window;
//   - a PDF, as a card with its first page, its name and size: a click reads it in Deepwater (all its pages, pdf.js);
//     ↗ opens it in the system's viewer (desktop).
// Both are read with notes.file.get (kept for the session): a data: URL for an image, the bytes for pdf.js.
import { useEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import type * as Pdfjs from 'pdfjs-dist'
// pdf.js's legacy build, as Bank Research's viewer (PdfPanel.tsx): the modern one needs Safari 26
import workerUrl from 'pdfjs-dist/legacy/build/pdf.worker.min.mjs?url'
import { t } from '../../../core/i18n'
import { inTauri, openPath } from '../../../core/ipc'
import * as api from '../../../api/notes'
import type { FileBlock } from '../../../api/notes'

const nt = (s: string, ...a: unknown[]) => t('notes', s, ...a)
let pdfjsLoad: Promise<typeof Pdfjs> | null = null
const loadPdfjs = () => (pdfjsLoad ??= import('pdfjs-dist/legacy/build/pdf.mjs').then((m) => { m.GlobalWorkerOptions.workerSrc = workerUrl; return m }, (e) => { pdfjsLoad = null; throw e }))
const mobile = /Android|iPhone|iPad/.test(navigator.userAgent) || (/Mac/.test(navigator.platform) && navigator.maxTouchPoints > 1)
export const sizeText = (n: number) => (n < 1024 ? `${n} B` : n < 1 << 20 ? `${(n / 1024).toFixed(0)} KB` : `${(n / (1 << 20)).toFixed(1)} MB`)
export const MIN_W = 80

function useUrl(note: string, b: FileBlock) {
  const [url, setUrl] = useState('')
  const [err, setErr] = useState('')
  useEffect(() => {
    let alive = true
    api.fileUrl(note, b.file, b.mime).then((u) => alive && setUrl(u), (e) => alive && setErr(String(e)))
    return () => { alive = false }
  }, [note, b.file])
  return { url, err }
}

export function FileView({ note, block, readOnly, locked = false, onChange, onRemove }: {
  note: string; block: FileBlock; readOnly: boolean; onChange: (b: FileBlock) => void; onRemove: () => void
  /** A locked note's file is encrypted on disk: it opens in the note only, never in the system's viewer. */
  locked?: boolean
}) {
  const { url, err } = useUrl(note, block)
  const [open, setOpen] = useState(false)
  const [dragW, setDragW] = useState<number | null>(null)
  const box = useRef<HTMLDivElement>(null)
  const system = inTauri && !mobile && !locked
    ? () => api.filePath(note, block.file).then(openPath).catch((e) => console.error('[notes] open', e))
    : null

  if (block.mime.startsWith('image/')) {
    const w = dragW ?? block.w ?? 1000
    // the corner's handle: the width (the height follows the picture)
    const resize = (e: React.PointerEvent<HTMLDivElement>) => {
      e.preventDefault()
      e.stopPropagation()
      const el = e.currentTarget
      el.setPointerCapture(e.pointerId)
      const full = box.current?.parentElement?.clientWidth || 1
      const x0 = e.clientX, w0 = (w / 1000) * full
      let cur = w
      const mv = (ev: PointerEvent) => { cur = Math.round(Math.max(MIN_W / full, Math.min(1, (w0 + ev.clientX - x0) / full)) * 1000); setDragW(cur) }
      const done = () => {
        el.removeEventListener('pointermove', mv)
        el.removeEventListener('pointerup', done)
        el.removeEventListener('pointercancel', done)
        setDragW(null)
        if (cur !== (block.w ?? 1000)) onChange({ ...block, w: cur })
      }
      el.addEventListener('pointermove', mv)
      el.addEventListener('pointerup', done)
      el.addEventListener('pointercancel', done)
    }
    return (
      <div ref={box} className="nt-img" style={{ width: `${w / 10}%` }}>
        <div className="nt-img-frame" style={block.r ? { aspectRatio: `1000 / ${block.r}` } : undefined} onClick={() => url && setOpen(true)}>
          {url ? <img src={url} alt={block.name} draggable={false} /> : <span className="nt-file-wait">{err ? nt('The file could not be read: %1', err) : ''}</span>}
        </div>
        {!readOnly ? (
          <>
            <div className="nt-img-tools">
              {system ? <button onClick={system} title={nt('Open in the system viewer')}>↗</button> : null}
              <button className="nt-remove" onClick={onRemove} title={nt('Delete the picture')}>✕</button>
            </div>
            <div className="nt-img-handle" onPointerDown={resize} title={nt('Drag to change the size')} />
          </>
        ) : null}
        {open ? <Lightbox onClose={() => setOpen(false)}><img className="nt-lightbox-img" src={url} alt={block.name} /></Lightbox> : null}
      </div>
    )
  }
  return (
    <div className="nt-pdf">
      <button className="nt-pdf-card" onClick={() => url && setOpen(true)} title={nt('Read the PDF')}>
        <PdfThumb note={note} file={block.file} ready={!!url} />
        <span className="nt-pdf-text">
          <b>{block.name}</b>
          <small>PDF · {sizeText(block.size)}{err ? ' · ' + nt('The file could not be read: %1', err) : ''}</small>
        </span>
      </button>
      <div className="nt-pdf-tools">
        {system ? <button onClick={system} title={nt('Open in the system viewer')}>↗</button> : null}
        {!readOnly ? <button className="nt-remove" onClick={onRemove} title={nt('Delete the PDF')}>✕</button> : null}
      </div>
      {open && url ? <Lightbox onClose={() => setOpen(false)} title={block.name} extra={system ? <button onClick={system}>{nt('OPEN IN THE VIEWER')} ↗</button> : null}><PdfPages note={note} file={block.file} /></Lightbox> : null}
    </div>
  )
}

/** Over the whole window: Esc, ✕ or a click beside it closes it. */
function Lightbox({ children, onClose, title, extra }: { children: React.ReactNode; onClose: () => void; title?: string; extra?: React.ReactNode }) {
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); onClose() } }
    window.addEventListener('keydown', k, true)
    return () => window.removeEventListener('keydown', k, true)
  }, [])
  return createPortal(
    <div className="nt-lightbox" onClick={(e) => { if (e.target === e.currentTarget) onClose() }}>
      <div className="nt-lightbox-bar">
        <span>{title ?? ''}</span>
        {extra}
        <button onClick={onClose} title={nt('Close (Esc)')}>✕</button>
      </div>
      <div className="nt-lightbox-body" onClick={(e) => { if (e.target === e.currentTarget) onClose() }}>{children}</div>
    </div>,
    document.body,
  )
}

/** The PDF's first page, small. */
/** The PDF opened with pdf.js; `loadingTask.destroy()` releases it. */
const pdfDoc = async (note: string, file: string) => {
  const task = (await loadPdfjs()).getDocument({ data: api.fromBase64(await api.fileData(note, file)) })
  return { doc: await task.promise, task }
}
function PdfThumb({ note, file, ready }: { note: string; file: string; ready: boolean }) {
  const cv = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    if (!ready) return
    let alive = true
    ;(async () => {
      const { doc, task } = await pdfDoc(note, file)
      const page = await doc.getPage(1)
      const v = page.getViewport({ scale: 1 })
      const scale = (84 * (window.devicePixelRatio || 1)) / v.width
      const vp = page.getViewport({ scale })
      const c = cv.current
      if (!alive || !c) { task.destroy(); return }
      c.width = vp.width
      c.height = vp.height
      await page.render({ canvas: c, canvasContext: c.getContext('2d')!, viewport: vp } as any).promise
      task.destroy()
    })().catch((e) => console.warn('[notes] pdf thumb', e))
    return () => { alive = false }
  }, [ready, file])
  return <canvas ref={cv} className="nt-pdf-thumb" />
}

/** Every page of the PDF, one under the other, drawn as they come into view. */
function PdfPages({ note, file }: { note: string; file: string }) {
  const box = useRef<HTMLDivElement>(null)
  const [n, setN] = useState(0)
  const [err, setErr] = useState('')
  const doc = useRef<Pdfjs.PDFDocumentProxy | null>(null)
  const task = useRef<{ destroy: () => unknown } | null>(null)
  useEffect(() => {
    let alive = true
    pdfDoc(note, file).then(({ doc: d, task: tk }) => { if (alive) { doc.current = d; task.current = tk; setN(Math.min(d.numPages, 500)) } else tk.destroy() }, (e) => setErr(String(e)))
    return () => { alive = false; task.current?.destroy(); doc.current = null; task.current = null }
  }, [file])
  useEffect(() => {
    const el = box.current
    if (!el || !n) return
    const width = Math.min(900, el.clientWidth - 24)
    const done = new Set<number>()
    const io = new IntersectionObserver((es) => {
      for (const e of es) {
        const i = Number((e.target as HTMLElement).dataset.page)
        if (!e.isIntersecting || done.has(i) || !doc.current) continue
        done.add(i)
        const c = e.target as HTMLCanvasElement
        doc.current.getPage(i).then((page) => {
          const v = page.getViewport({ scale: 1 })
          const dpr = window.devicePixelRatio || 1
          const vp = page.getViewport({ scale: (width * dpr) / v.width })
          c.width = vp.width
          c.height = vp.height
          c.style.height = `${(vp.height / vp.width) * width}px`
          return page.render({ canvas: c, canvasContext: c.getContext('2d')!, viewport: vp } as any).promise
        }).catch((er) => console.warn('[notes] pdf page', er))
      }
    }, { root: el.parentElement, rootMargin: '600px 0px' })
    el.querySelectorAll('canvas').forEach((c) => { (c as HTMLCanvasElement).style.width = `${width}px`; (c as HTMLCanvasElement).style.height = `${width * 1.414}px`; io.observe(c) })
    return () => io.disconnect()
  }, [n])
  if (err) return <div className="nt-pdf-err">{nt('The PDF could not be read: %1', err)}</div>
  return <div ref={box} className="nt-pdf-pages">{Array.from({ length: n }, (_, i) => <canvas key={i} data-page={i + 1} />)}</div>
}
