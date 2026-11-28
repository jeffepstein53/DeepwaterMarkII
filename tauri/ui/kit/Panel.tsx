import type { CSSProperties, ReactNode } from 'react'
import { Tip } from './Tip'

/** Dark box, thin border, amber corner brackets, letter-spaced title with an optional ⓘ tooltip; controls at `right`. */
export function Panel(props: {
  title?: string; info?: string; right?: ReactNode; children?: ReactNode; highlighted?: boolean
  brackets?: { tl?: boolean; br?: boolean }; titleHeight?: number; padding?: string; className?: string; style?: CSSProperties
  bodyStyle?: CSSProperties
}) {
  const { title, info, right, children, highlighted, brackets, titleHeight, padding, className, style, bodyStyle } = props
  const cls = ['dw-panel', highlighted && 'hi', brackets?.tl === false && 'no-tl', brackets?.br === false && 'no-br', className].filter(Boolean).join(' ')
  return (
    <div className={cls} style={style}>
      {title ? (
        <div className="dw-panel-head" style={titleHeight ? { height: titleHeight } : undefined}>
          <span className="dw-panel-title">{title}</span>
          {info ? <Tip text={info}><span className="dw-panel-info">ⓘ</span></Tip> : null}
          {right ? <div className="dw-panel-right">{right}</div> : null}
        </div>
      ) : null}
      <div className="dw-panel-body" style={{ ...(padding ? { padding } : {}), ...bodyStyle }}>{children}</div>
    </div>
  )
}
