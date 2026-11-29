// The app shell's services around the header (the Qt app's MainWindow and main.cpp): the documentation and update windows
// (shellHooks.help / shellHooks.update), keyboard shortcuts, the macOS menu's items (event `app.menu`), system
// notifications from Rust services (event `app.notify`) and a click on one (`app.notification.clicked`: its page opens),
// the interface zoom, the pages built ahead in the background, the windows asked for at launch (DW_SHELL_OPEN = options
// | updates | help:<chapter>[#section], DW_HELP_SEARCH), the self-test and the dev audits.
import { useEffect, useRef, useState } from 'react'
import { inTauri } from '../core/ipc'
import { hook, useEvent } from '../core/page'
import { shellHooks } from './hooks'
import { TABS } from './nav'
import { HelpWindow } from './HelpWindow'
import { UpdateDialog } from './UpdateDialog'
import { notify } from './notify'
import { apply as applyZoom, step as zoomStep } from './zoom'
import { schedulePreloads } from './PageHost'
import { runSelfTest } from './selftest'
import { runAudits } from './audit'

const isMac = /Mac|iPhone|iPad/.test(navigator.platform)
let launchHandled = false

export function ShellLayer({ main, sub, onNavigate }: { main: number; sub: number; onNavigate: (m: number, s: number) => void }) {
  const [help, setHelp] = useState<{ chapter: string; section?: string; search?: string } | null>(null)
  const [update, setUpdate] = useState(false)
  const pos = useRef({ main, sub })
  pos.current = { main, sub }
  const openHelp = (topic?: string, search?: string) => {
    const [chapter, section] = (topic || TABS[pos.current.main]?.id || 'start').split('#')
    setHelp({ chapter, section, search })
  }
  useEffect(() => {
    shellHooks.setHelp((topic?: string) => openHelp(topic))
    shellHooks.setUpdate(() => setUpdate(true))
  }, [])
  // launch: zoom, preloads, the window asked for by a flag
  useEffect(() => {
    applyZoom()
    if (!hook('DW_NO_PRELOAD')) schedulePreloads(4000)
    if (launchHandled) return
    launchHandled = true
    if (hook('DW_SELFTEST')) setTimeout(() => { runSelfTest().catch((e) => console.error('[selftest]', e)) }, 3000)
    if (hook('DW_LAYOUT_AUDIT') || hook('DW_PERF_AUDIT')) setTimeout(() => { runAudits() }, 500)
    const go = hook('DW_GOTO')   // --goto tab/sub --goto-at ms
    if (go) setTimeout(() => shellHooks.navigate(go), Number(hook('DW_GOTO_AT') ?? 5000))
    const o = hook('DW_SHELL_OPEN')
    if (!o) return
    setTimeout(() => {
      if (o === 'options') shellHooks.openOptions()
      else if (o === 'updates') setUpdate(true)
      else if (o.startsWith('help:')) openHelp(o.slice(5), hook('DW_HELP_SEARCH') ?? undefined)
    }, 300)
  }, [])
  const menu = (id: string) => {
    if (id === 'settings') shellHooks.openOptions()
    else if (id === 'zoom-in') zoomStep(1)
    else if (id === 'zoom-out') zoomStep(-1)
    else if (id === 'zoom-reset') zoomStep(0)
    else if (id === 'help') openHelp()
  }
  useEvent<{ id: string }>('app.menu', (p) => menu(p.id))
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
  // keyboard: Cmd/Ctrl+1..9 the main tabs, Cmd+[ / Cmd+] the sub-tabs, F1 / Cmd+? the documentation, Cmd+, the options,
  // Cmd+= / Cmd+- / Cmd+0 the zoom (on macOS inside Tauri the menu's accelerators do the last ones)
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      const mod = isMac ? e.metaKey : e.ctrlKey
      const menuDoes = inTauri && isMac
      if (e.key === 'F1' && !menuDoes) { e.preventDefault(); openHelp(); return }
      if (!mod || e.altKey) return
      if (/^[1-9]$/.test(e.key) && !e.shiftKey) {
        const i = Number(e.key) - 1
        if (i < TABS.length) { e.preventDefault(); onNavigate(i, 0) }
        return
      }
      if (e.key === ']' || e.key === '[') {
        e.preventDefault()
        const n = TABS[pos.current.main].subs.length
        onNavigate(pos.current.main, (pos.current.sub + (e.key === ']' ? 1 : -1) + n) % n)
        return
      }
      // Cmd+? (QKeySequence::HelpContents): the menu's Help item has F1 only
      if (e.key === '?' || (e.shiftKey && e.key === '/')) { e.preventDefault(); openHelp(); return }
      if (menuDoes) return
      if (e.key === ',') { e.preventDefault(); shellHooks.openOptions() }
      else if (e.key === '=' || e.key === '+') { e.preventDefault(); zoomStep(1) }
      else if (e.key === '-') { e.preventDefault(); zoomStep(-1) }
      else if (e.key === '0') { e.preventDefault(); zoomStep(0) }
    }
    window.addEventListener('keydown', k)
    return () => window.removeEventListener('keydown', k)
  }, [onNavigate])
  return (
    <>
      {help ? <HelpWindow chapter={help.chapter} section={help.section} search={help.search} onClose={() => setHelp(null)} /> : null}
      {update ? <UpdateDialog onClose={() => setUpdate(false)} /> : null}
    </>
  )
}
