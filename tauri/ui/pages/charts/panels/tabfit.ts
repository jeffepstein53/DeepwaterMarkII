// Tab bars short of room (the Qt port's style::TabBar, 2.5.0): each label stays whole; the tabs first narrow their
// padding (10 → 6 px), then the last ones move into a ⋯ menu beside the bar's icons (the bottom panel's show / hide
// chevron stays at the right edge). The menu lists the hidden tabs, the current one checked. In a 1024 px window the
// chevron was cut off, and in French gone with half of "Indicator editor".
import { esc, tr, $$ } from '../util'
import { ICON, svg } from '../icons'

/** Fits `bar` (a .tabs row of button[data-tab], optional .spacer and button.icon) to its width, now and on resize. */
export function fitTabs(bar: HTMLElement, root: HTMLElement): () => void {
  const more = document.createElement('button')
  more.className = 'icon tab-more'
  more.title = tr('More')
  more.innerHTML = svg(ICON.more)
  more.style.display = 'none'
  // the ⋯ goes before the pinned icons (Qt: the pin row holds the icons, then ⋯) — at the bar's end when it has none
  const firstIcon = bar.querySelector<HTMLElement>(':scope > button.icon')
  bar.insertBefore(more, firstIcon)
  const tabs = () => $$<HTMLButtonElement>(':scope > button[data-tab]', bar)
  const fits = () => bar.scrollWidth <= bar.clientWidth + 0.5
  const place = () => {
    if (!bar.isConnected || bar.clientWidth === 0) return
    bar.classList.remove('tight')
    more.style.display = 'none'
    for (const b of tabs()) b.style.display = ''
    if (fits()) return
    bar.classList.add('tight')
    if (fits()) return
    more.style.display = ''
    const list = tabs()
    for (let i = list.length - 1; i > 0 && !fits(); i--) list[i].style.display = 'none'
  }
  more.onclick = (e) => {
    e.stopPropagation()
    root.querySelector('.menu')?.remove()
    const m = document.createElement('div')
    m.className = 'menu'
    for (const b of tabs()) {
      if (b.style.display !== 'none') continue
      const d = document.createElement('div')
      d.style.position = 'relative'
      if (b.classList.contains('active')) d.className = 'on'
      d.innerHTML = esc(b.textContent || '')
      d.onclick = () => { m.remove(); b.click() }
      m.appendChild(d)
    }
    root.appendChild(m)
    const r = more.getBoundingClientRect(), rr = root.getBoundingClientRect()
    m.style.right = `${Math.max(0, rr.right - r.right)}px`
    // below the button, or above it when the menu would leave the page (the bottom panel's bar)
    const below = r.bottom - rr.top
    m.style.top = below + m.offsetHeight <= rr.height ? `${below}px` : `${Math.max(0, r.top - rr.top - m.offsetHeight)}px`
    const close = (ev: MouseEvent) => { if (!m.contains(ev.target as Node)) { m.remove(); document.removeEventListener('mousedown', close, true) } }
    setTimeout(() => document.addEventListener('mousedown', close, true), 0)
  }
  const ro = new ResizeObserver(() => place())
  ro.observe(bar)
  // labels change with the language; the active tab's state with a click
  requestAnimationFrame(place)
  return () => ro.disconnect()
}
