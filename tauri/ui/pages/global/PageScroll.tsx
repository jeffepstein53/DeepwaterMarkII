// Vertical page scroller of the Global pages (the Qt app's global::PageScroll): no visible scroll bars (wheel /
// trackpad only), transparent. The page lays its content out for the viewport's width and height and gives the content
// height (≥ the viewport); below the reference height the page then scrolls.
// Test hook: DW_PAGE_SCROLL=<px> scrolls the content (check the parts below the fold on small windows).
import { useEffect, useRef, type CSSProperties, type ReactNode } from 'react'
import { hook } from '../../core/page'
import { useSize } from './Painted'

export function PageScroll(props: { top: number; height?: number; contentHeight: (w: number, vh: number) => number; children: (w: number, vh: number) => ReactNode; contentStyle?: CSSProperties; hidden?: boolean; left?: number; width?: number }) {
  const ref = useRef<HTMLDivElement>(null)
  const { w, h } = useSize(ref)
  useEffect(() => {
    const v = Number(hook('DW_PAGE_SCROLL'))
    if (v > 0) { const t = setTimeout(() => { if (ref.current) ref.current.scrollTop = v }, 300); return () => clearTimeout(t) }
  }, [w > 0])
  const ch = w > 0 ? Math.max(h, props.contentHeight(w, h)) : 0
  return (
    <div ref={ref} className="gl-scroll" style={{ top: props.top, left: props.left ?? 0, right: props.width != null ? undefined : 0, width: props.width,
      bottom: props.height != null ? undefined : 0, height: props.height, display: props.hidden ? 'none' : undefined }}>
      <div className="gl-content" style={{ height: ch, ...props.contentStyle }}>{w > 0 ? props.children(w, h) : null}</div>
    </div>
  )
}
