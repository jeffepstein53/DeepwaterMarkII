import { usePageActive } from '../core/page'
/** "● LIVE" badge; the dot pulses while live (and the page is visible), grey "STALE"/"OFFLINE" otherwise. */
export function LiveBadge({ live = true, text = 'LIVE' }: { live?: boolean; text?: string }) {
  const active = usePageActive()
  return <span className={`dw-live ${live ? (active ? 'on' : '') : 'off'}`}><i />{text}</span>
}
