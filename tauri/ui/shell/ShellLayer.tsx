// The app shell's services around the header (the Qt app's MainWindow and main.cpp): the documentation and update windows
// (shellHooks.help / shellHooks.update), keyboard shortcuts and the macOS menu's items (shell/keymap), system
// notifications from Rust services (event `app.notify`) and a click on one (`app.notification.clicked`: its page opens),
// the interface zoom, the pages built ahead in the background, the windows asked for at launch (DW_SHELL_OPEN = options
// | updates | help:<chapter>[#section], DW_HELP_SEARCH), the self-test and the dev audits.
import { useEffect, useRef, useState } from 'react'
import { hook, useEvent } from '../core/page'
import { shellHooks } from './hooks'
import { TABS } from './nav'
import { hiddenNow, visibleMains, visibleSubs } from './hidden'
import { HelpWindow } from './HelpWindow'
import { UpdateDialog } from './UpdateDialog'
import { ClaudeWindow } from './ClaudeWindow'
import { askNotifications, notify } from './notify'
import { apply as applyZoom, step as zoomStep } from './zoom'
import { schedulePreloads } from './PageHost'
import { mobileOs } from '../core/touch'
import { loadSpaces } from './spaces'
import { inTauri } from '../core/ipc'
import { alertsGet } from '../api/app'
import { runSelfTest } from './selftest'
import { runAudits } from './audit'
import { installKeymap, handle, isIOS, phone } from './keymap'

/** A phone on mobile data or with data saver on (Android's webview says so; iOS's does not): the hidden pages are not
 *  preloaded at launch, each a few dozen requests for pages that may not be opened; they load on their first visit. */
function meteredPhone(): boolean {
  const c = (navigator as Navigator & { connection?: { saveData?: boolean; type?: string } }).connection
  return mobileOs() && !!c && (!!c.saveData || c.type === 'cellular')
}

// iOS / iPadOS and Android: the Qt app's Q_OS_IOS branches
const isTouch = isIOS || /Android/.test(navigator.userAgent)
let launchHandled = false

export function ShellLayer({ main, sub, onNavigate }: { main: number; sub: number; onNavigate: (m: number, s: number) => void }) {
  const [help, setHelp] = useState<{ chapter: string; section?: string; search?: string } | null>(null)
  const [update, setUpdate] = useState(false)
  // the Claude window (⌘M): opened, focused when open elsewhere, closed when it has the focus
  const [claude, setClaude] = useState(false)
  const [claudeFocus, setClaudeFocus] = useState(0)
  const pos = useRef({ main, sub })
  pos.current = { main, sub }
  const openHelp = (topic?: string, search?: string) => {
    const tb = TABS[pos.current.main]
    const [chapter, section] = (topic || (tb && !tb.custom ? tb.id : 'start')).split('#')
    setHelp({ chapter, section, search })
  }
  useEffect(() => {
    shellHooks.setHelp((topic?: string) => openHelp(topic))
    shellHooks.setUpdate(() => setUpdate(true))
  }, [])
  // launch: zoom, preloads, the window asked for by a flag
  useEffect(() => {
    applyZoom()
    // a computer: from 1.5 s, one page every 0.8 s, the other spaces' pages first (their data is ready on disk: the
    // background daemon's snapshots and cache); a phone: the first list, as before
    if (!hook('DW_NO_PRELOAD') && !meteredPhone()) {
      if (mobileOs()) schedulePreloads(4000)
      else schedulePreloads(1500, 800, loadSpaces().list.flatMap((sp) => sp.panes))
    }
    if (launchHandled) return
    launchHandled = true
    if (hook('DW_SELFTEST')) setTimeout(() => { runSelfTest().catch((e) => console.error('[selftest]', e)) }, 3000)
    if (hook('DW_LAYOUT_AUDIT') || hook('DW_PERF_AUDIT')) setTimeout(() => { runAudits() }, 500)
    const go = hook('DW_GOTO')   // --goto tab/sub --goto-at ms
    if (go) setTimeout(() => shellHooks.navigate(go), Number(hook('DW_GOTO_AT') ?? 5000))
    // tests: the screen capture (⌘⇧S) that long after launch, with the zones kept in the profile's settings
    const cap = hook('DW_CAPTURE_AT')
    if (cap && !phone) setTimeout(() => { import('./capture').then((m) => m.captureKept()) }, Number(cap))
    const o = hook('DW_SHELL_OPEN')
    if (!o) return
    setTimeout(() => {
      if (o === 'options') shellHooks.openOptions()
      else if (o === 'updates') setUpdate(true)
      else if (o.startsWith('help:')) openHelp(o.slice(5), hook('DW_HELP_SEARCH') ?? undefined)
    }, 300)
  }, [])
  // touch (a phone, a tablet, DW_TOUCH_SIM=1): a page's first text field could take the focus as it shows, and on iOS
  // that opens the keyboard over the page; nothing is focused until the user taps a field (the Qt app's MainWindow::open)
  useEffect(() => {
    if (!isTouch && hook('DW_TOUCH_SIM') !== '1') return
    const h = setTimeout(() => {
      const f = document.activeElement as HTMLElement | null
      if (f && (f.tagName === 'INPUT' || f.tagName === 'TEXTAREA' || f.isContentEditable)) f.blur()
    }, 0)
    return () => clearTimeout(h)
  }, [main, sub])
  // a phone's first launch: the permission to notify asked while the app is on screen, alerts being on by default (their
  // notifications come from Rust there, which cannot ask); later only when an alert is turned on in Options
  useEffect(() => {
    if (!inTauri || !mobileOs() || localStorage.getItem('dw.notify.asked')) return
    const h = setTimeout(async () => {
      if (document.visibilityState !== 'visible') return
      localStorage.setItem('dw.notify.asked', '1')
      try {
        const a = await alertsGet()
        if (a.results || a.problems) await askNotifications()
      } catch (e) { console.warn('[notify] first ask', e) }
    }, 4000)
    return () => clearTimeout(h)
  }, [])
  useEvent<{ title: string; body: string; page: string; sound: boolean; warning: boolean }>('app.notify', (p) => notify(p.title, p.body, p.page, { sound: p.sound, warning: p.warning }))
  // a notification clicked: the window came forward (src-tauri), its page opens (the Qt app's Alerts::openRequested)
  useEvent<{ page: string }>('app.notification.clicked', (p) => { if (p.page) shellHooks.navigate(p.page) })
  // Windows: an alert clicked in the notification area (dw-app winnotify, the Qt app's Alerts::openRequested) opens its page
  useEvent<{ page: string }>('app.open', (p) => { if (p.page) shellHooks.navigate(p.page) })
  // a file dropped on the window must not replace the page (Windows: Tauri's file-drop handler is off for the page's
  // own drag and drop, src-tauri/src/lib.rs); no page takes file drops, as in the Qt app
  useEffect(() => {
    const files = (e: DragEvent) => !!e.dataTransfer && Array.from(e.dataTransfer.types).includes('Files')
    const over = (e: DragEvent) => { if (files(e)) { e.preventDefault(); e.dataTransfer!.dropEffect = 'none' } }
    const drop = (e: DragEvent) => { if (files(e)) e.preventDefault() }
    window.addEventListener('dragover', over)
    window.addEventListener('drop', drop)
    return () => { window.removeEventListener('dragover', over); window.removeEventListener('drop', drop) }
  }, [])
  // keyboard (shell/keymap: the keys are the user's, Options › Keymap): the main tabs shown (hidden ones are skipped,
  // shell/hidden.ts), the sub-tabs shown of the current tab, the documentation, the options, the zoom; the macOS menu
  // bar runs the ones it shows (event `app.menu`, routed by the keymap)
  useEffect(() => {
    installKeymap()
    const offs = [
      ...Array.from({ length: 10 }, (_, n) => handle(`tab.${n + 1}`, () => {
        const h = hiddenNow(), mains = visibleMains(h)
        if (n >= mains.length) return false
        onNavigate(mains[n], visibleSubs(h, mains[n])[0] ?? 0)
      })),
      ...(['sub.next', 'sub.prev'] as const).map((id) => handle(id, () => {
        const { main: m, sub: s } = pos.current
        const vis = visibleSubs(hiddenNow(), m)
        const l = vis.includes(s) ? vis : [...vis, s].sort((a, b) => a - b)   // the current one even when hidden
        const n = l.length
        onNavigate(m, l[(l.indexOf(s) + (id === 'sub.next' ? 1 : -1) + n) % n])
      })),
      handle('help', () => openHelp()),
      handle('options', () => shellHooks.openOptions()),
      handle('claude', () => {
        const w = document.querySelector('.cw-win')
        if (!w) setClaude(true)
        else if (w.contains(document.activeElement)) setClaude(false)
        else setClaudeFocus((n) => n + 1)
      }),
      // the screen capture into the last note (shell/capture.ts, loaded on first use): computers only
      ...(phone ? [] : [
        handle('capture', () => { import('./capture').then((m) => m.captureKept()) }),
        handle('capture.zone', () => { import('./capture').then((m) => m.chooseZones()) }),
      ]),
      handle('zoom.in', () => zoomStep(1)),
      handle('zoom.out', () => zoomStep(-1)),
      handle('zoom.reset', () => zoomStep(0)),
    ]
    return () => offs.forEach((f) => f())
  }, [onNavigate])
  return (
    <>
      {help ? <HelpWindow chapter={help.chapter} section={help.section} search={help.search} onClose={() => setHelp(null)} /> : null}
      {update ? <UpdateDialog onClose={() => setUpdate(false)} /> : null}
      {claude ? <ClaudeWindow focusReq={claudeFocus} onClose={() => setClaude(false)} /> : null}
    </>
  )
}
