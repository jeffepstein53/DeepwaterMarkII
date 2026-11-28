/** Row of toggle pills ("ALL 581 | DATA 517 | MOVERS 25"); exactly one active. */
export function PillBar(props: {
  items: string[]; current: number; onChange: (i: number) => void; counts?: (number | null)[]
  variant?: 'filled' | 'boxed' | 'underline'; px?: number
}) {
  const { items, current, onChange, counts, variant = 'filled', px } = props
  return (
    <div className={`dw-pills ${variant}`} style={px ? ({ '--pill-px': `${px}px` } as React.CSSProperties) : undefined}>
      {items.map((it, i) => (
        <button key={i} className={`dw-pill${i === current ? ' on' : ''}`} onClick={() => i !== current && onChange(i)}>
          {it}
          {counts && counts[i] != null && counts[i]! >= 0 ? <span className="n">{counts[i]}</span> : null}
        </button>
      ))}
    </div>
  )
}
