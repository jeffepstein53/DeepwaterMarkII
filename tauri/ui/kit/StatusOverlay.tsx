/** Placeholder shown while data loads or when a source fails: centered muted text over its parent (position: relative). */
export function StatusOverlay({ loading, error, text }: { loading?: boolean | string; error?: string | null; text?: string }) {
  if (error) return <div className="dw-status error">{error}</div>
  if (loading) return <div className="dw-status">{typeof loading === 'string' ? loading : 'Loading'}…</div>
  if (text) return <div className="dw-status">{text}</div>
  return null
}
