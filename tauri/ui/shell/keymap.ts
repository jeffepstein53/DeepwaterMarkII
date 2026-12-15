// The keymap: Deepwater's window-wide keyboard shortcuts, each an action with default keys the user can change in
// Options › Keymap (setting `ui.keymap`: {action: keys[]} for the changed actions only). One listener runs them all; the
// shell and the window register what each action does (handle). A page's own keys (Charts, Escape in a panel…) are not
// here.
//
// A key combination is written "Ctrl+Alt+Shift+Mod+K": Mod is Cmd on macOS and iOS, Ctrl elsewhere (where Ctrl is then
// always Mod); a character typed with Shift ("?", "+") is written without it. Digits come from the physical key, so ⌘1
// works on an AZERTY keyboard too. A combination needs Mod, Ctrl or Alt, unless it is a function key (F1…F24), so that
// typing in a field never runs one; the system's own (copy, paste, undo, hide…) cannot be taken.
//
// The macOS menu bar (src-tauri/src/lib.rs) shows the first key of its items' actions as their shortcut and runs them
// itself (event `app.menu`): the listener leaves those keys to it. The menu's keys follow the keymap (`menu_keys`) and
// are lifted while Options records a new one, so that the menu does not run the key being recorded.
import { get, set } from '../core/settings'
import { inTauri, on } from '../core/ipc'
import { t } from '../core/i18n'

export const isMac = /Mac|iPhone|iPad/.test(navigator.platform)
// iOS / iPadOS (an iPad's webview says Mac but has a touch screen): no menu bar there
export const isIOS = /iPhone|iPad/.test(navigator.userAgent) || (/Mac/.test(navigator.platform) && navigator.maxTouchPoints > 1)
const macMenu = inTauri && isMac && !isIOS
/** iOS, iPadOS or Android: no screen capture shortcuts there. */
export const phone = isIOS || /Android/.test(navigator.userAgent)

export interface Action { id: string; label: () => string; defaults: string[]; menu?: string }
const kt = (s: string, ...a: unknown[]) => t('keymap', s, ...a)
// written out, so the i18n check finds each text
const TAB_LABELS = [() => kt('Open the 1st tab shown'), () => kt('Open the 2nd tab shown'), () => kt('Open the 3rd tab shown'),
  () => kt('Open the 4th tab shown'), () => kt('Open the 5th tab shown'), () => kt('Open the 6th tab shown'),
  () => kt('Open the 7th tab shown'), () => kt('Open the 8th tab shown'), () => kt('Open the 9th tab shown'), () => kt('Open the 10th tab shown')]

/** The actions, in the order Options lists them. `menu`: the id of the macOS menu item that runs it. */
export const ACTIONS: Action[] = [
  ...TAB_LABELS.map((lb, i) => ({
    id: `tab.${i + 1}`, label: lb,
    // ⌘0 is the zoom's actual size, except on an iPad (no zoom keys there): the 10th tab, as in the Qt app
    defaults: i < 9 ? [`Mod+${i + 1}`] : isIOS ? ['Mod+0'] : [],
  })),
  { id: 'sub.next', label: () => kt('Next sub-tab'), defaults: ['Mod+]'] },
  { id: 'sub.prev', label: () => kt('Previous sub-tab'), defaults: ['Mod+['] },
  { id: 'split', label: () => kt('Split view'), defaults: ['Mod+B'], menu: 'split' },
  { id: 'close-pane', label: () => (macMenu ? kt('Close the framed half (split view) or the space, otherwise quit') : kt('Close the framed half (split view) or the space')), defaults: ['Mod+Q'], menu: 'quit' },
  // the arrows are not in the menu: a menu key would take ⌘← / ⌘→ from the text fields (start / end of the line)
  { id: 'space.new', label: () => kt('New space'), defaults: ['Mod+N'], menu: 'new-space' },
  { id: 'space.next', label: () => kt('Next space'), defaults: ['Mod+Right'] },
  { id: 'space.prev', label: () => kt('Previous space'), defaults: ['Mod+Left'] },
  { id: 'widgets', label: () => kt('Widget panel of your own tab (edit mode)'), defaults: ['Mod+W'] },
  { id: 'claude', label: () => kt('Claude window (chat)'), defaults: ['Mod+M'], menu: 'claude' },
  // the screen capture into the last note (shell/capture.ts): computers only
  ...(phone ? [] : [
    { id: 'capture', label: () => kt('Capture the zone of the page into the last note'), defaults: ['Shift+Mod+S'] },
    { id: 'capture.zone', label: () => kt('Choose the zone to capture'), defaults: ['Shift+Mod+A'] },
  ]),
  { id: 'options', label: () => kt('Options'), defaults: ['Mod+,'], menu: 'settings' },
  { id: 'help', label: () => kt('Documentation'), defaults: ['F1', 'Mod+?'], menu: 'help' },
  { id: 'zoom.in', label: () => kt('Zoom in'), defaults: isIOS ? [] : ['Mod+=', 'Mod++'], menu: 'zoom-in' },
  { id: 'zoom.out', label: () => kt('Zoom out'), defaults: isIOS ? [] : ['Mod+-'], menu: 'zoom-out' },
  { id: 'zoom.reset', label: () => kt('Actual size'), defaults: isIOS ? [] : ['Mod+0'], menu: 'zoom-reset' },
]
const byId = new Map(ACTIONS.map((a) => [a.id, a]))

const KEY = 'ui.keymap'
type Keymap = Record<string, string[]>
const saved = (): Keymap => { const v = get<Keymap>(KEY, {}); return v && typeof v === 'object' ? v : {} }
/** The keys of an action now: the user's own, or its defaults. */
export function keysOf(id: string, km = saved()): string[] {
  const v = km[id]
  return Array.isArray(v) ? v.filter((c) => typeof c === 'string') : byId.get(id)?.defaults ?? []
}
export const isDefault = (id: string, km = saved()) => !Array.isArray(km[id])
/** The action a combination runs now, if any. */
export function actionOf(combo: string, km = saved()): string | null {
  for (const a of ACTIONS) if (keysOf(a.id, km).includes(combo)) return a.id
  return null
}
/** Gives an action these keys (null: its defaults again); a key another action had is taken from it. Returns the
 *  actions that lost a key. */
export function setKeys(id: string, keys: string[] | null): string[] {
  const km = { ...saved() }
  const lost: string[] = []
  if (keys) {
    for (const a of ACTIONS) {
      if (a.id === id) continue
      const cur = keysOf(a.id, km)
      const left = cur.filter((c) => !keys.includes(c))
      if (left.length !== cur.length) { km[a.id] = left; lost.push(a.id) }
    }
  }
  if (keys) km[id] = keys; else delete km[id]
  // an action given back its own defaults is stored as default
  for (const a of ACTIONS) if (Array.isArray(km[a.id]) && km[a.id].join('|') === a.defaults.join('|')) delete km[a.id]
  set(KEY, Object.keys(km).length ? km : null)
  syncMenu()
  return lost
}
/** Every action back to its defaults. */
export function resetAll() { set(KEY, null); syncMenu() }

// ---- combinations ----
const MOD_ORDER = ['Ctrl', 'Alt', 'Shift', 'Mod']
// the character of a punctuation key from its physical key, when Alt changes what it types (macOS: Alt+[ types “)
const CODE_CHARS: Record<string, string> = { Comma: ',', Period: '.', Slash: '/', Semicolon: ';', Quote: "'", BracketLeft: '[',
  BracketRight: ']', Backslash: '\\', Backquote: '`', Minus: '-', Equal: '=' }
const NAMED: Record<string, string> = { ArrowUp: 'Up', ArrowDown: 'Down', ArrowLeft: 'Left', ArrowRight: 'Right', ' ': 'Space' }

/** The combination of a key press, or null for a modifier alone. */
export function comboOf(e: KeyboardEvent): string | null {
  if (['Meta', 'Control', 'Alt', 'Shift', 'CapsLock', 'OS', 'Fn', 'Dead', 'Process', 'Unidentified'].includes(e.key)) return null
  const mod = isMac ? e.metaKey : e.ctrlKey
  let key: string, shiftShown = true
  const digit = /^(?:Digit|Numpad)([0-9])$/.exec(e.code)
  if (digit) key = digit[1]
  else if (/^F\d{1,2}$/.test(e.key)) key = e.key
  else if (/^Key[A-Z]$/.test(e.code) && (e.altKey || !/^[a-z]$/i.test(e.key))) key = e.code.slice(3)   // Alt changes the letter typed
  else if (e.altKey && CODE_CHARS[e.code]) key = CODE_CHARS[e.code]
  else if (e.key.length === 1) {
    key = /^[a-z]$/i.test(e.key) ? e.key.toUpperCase() : e.key
    if (e.shiftKey && key === '/') key = '?'
    if (!/^[A-Z]$/.test(key)) shiftShown = false   // "?" or "+": the Shift is in the character
  } else key = NAMED[e.key] ?? e.key
  const mods: string[] = []
  if (isMac && e.ctrlKey) mods.push('Ctrl')
  if (e.altKey) mods.push('Alt')
  if (e.shiftKey && shiftShown) mods.push('Shift')
  if (mod) mods.push('Mod')
  return [...mods, key].join('+')
}
function split(combo: string): { mods: string[]; key: string } {
  // the key is the last part, and may itself be "+"
  const m = /^((?:(?:Ctrl|Alt|Shift|Mod)\+)*)(.+)$/.exec(combo)
  return m ? { mods: m[1].split('+').filter(Boolean), key: m[2] } : { mods: [], key: combo }
}

const RESERVED = ['Mod+C', 'Mod+V', 'Mod+X', 'Mod+Z', 'Shift+Mod+Z', 'Mod+A',
  ...(isMac ? ['Mod+H', 'Alt+Mod+H', 'Ctrl+Mod+F', 'Mod+Tab', 'Mod+Space'] : ['Mod+Y', 'Alt+F4'])]
/** Why a combination cannot be a shortcut, or null when it can. */
export function refusal(combo: string): string | null {
  const { mods, key } = split(combo)
  if (!mods.some((m) => m !== 'Shift') && !/^F\d{1,2}$/.test(key)) return isMac ? kt('A shortcut needs ⌘, ⌃ or ⌥ (or is a function key).') : kt('A shortcut needs Ctrl or Alt (or is a function key).')
  if (RESERVED.includes(combo) || key === 'Escape') return kt('%1 is kept by the system.', label(combo))
  return null
}

/** A combination as shown: ⌃⌥⇧⌘K on macOS, Ctrl+Alt+Shift+K elsewhere. */
export function label(combo: string): string {
  const { mods, key } = split(combo)
  const k = key === 'Space' ? (isMac ? '␣' : 'Space') : key === 'Up' ? '↑' : key === 'Down' ? '↓' : key === 'Left' ? '←' : key === 'Right' ? '→' : key
  if (isMac) return MOD_ORDER.filter((m) => mods.includes(m)).map((m) => ({ Ctrl: '⌃', Alt: '⌥', Shift: '⇧', Mod: '⌘' } as Record<string, string>)[m]).join('') + k
  return [...MOD_ORDER.filter((m) => mods.includes(m)).map((m) => (m === 'Mod' ? 'Ctrl' : m)), k].join('+')
}

/** The menu accelerator of a combination (Tauri's syntax), or null when the menu cannot show it. */
function accelerator(combo: string): string | null {
  const { mods, key } = split(combo)
  let k = key
  const extra: string[] = []
  if (key === '+') { k = '='; extra.push('Shift') }
  else if (key === '?') { k = '/'; extra.push('Shift') }
  else if (!/^(?:[A-Z0-9]|F\d{1,2}|[,.\/;'\[\]\\`=-]|Up|Down|Left|Right|Space|Enter|Tab|Backspace|Delete|Home|End|PageUp|PageDown)$/.test(key)) return null
  const names: Record<string, string> = { Mod: 'CmdOrCtrl', Ctrl: 'Ctrl', Alt: 'Alt', Shift: 'Shift' }
  const all = [...mods, ...extra]
  return [...MOD_ORDER.filter((m) => all.includes(m)).map((m) => names[m]), k].join('+')
}
/** The key the macOS menu runs an action by: the first of its keys the menu can show. */
function menuKey(id: string, km = saved()): string | null {
  if (!macMenu || !byId.get(id)?.menu) return null
  return keysOf(id, km).find((c) => accelerator(c) !== null) ?? null
}

let paused = false
/** Gives the macOS menu items the keymap's keys (none while Options records a key). */
export function syncMenu() {
  if (!macMenu) return
  const km = saved()
  const keys: Record<string, string | null> = {}
  for (const a of ACTIONS) if (a.menu) { const c = paused ? null : menuKey(a.id, km); keys[a.menu] = c ? accelerator(c) : null }
  import('@tauri-apps/api/core').then(({ invoke }) => invoke('menu_keys', { keys })).catch((e) => console.error('[keymap] menu', e))
}
/** Options is recording a key: no shortcut runs, the menu's keys are lifted. */
export function setRecording(on: boolean) {
  if (paused === on) return
  paused = on
  syncMenu()
}

// ---- running them ----
type Handler = () => boolean | void   // false: not done (the key goes on as usual)
const handlers = new Map<string, Handler>()
/** What an action does; returns the function that removes it. */
export function handle(id: string, f: Handler): () => void {
  handlers.set(id, f)
  return () => { if (handlers.get(id) === f) handlers.delete(id) }
}
/** Runs an action now (a menu item, a button). */
export function run(id: string): boolean {
  const f = handlers.get(id)
  return !!f && f() !== false
}
const MENU_ACTION: Record<string, string> = Object.fromEntries(ACTIONS.filter((a) => a.menu).map((a) => [a.menu!, a.id]))

let installed = false
/** The window's one keyboard listener and the menu's items (once). */
// Windows: WebView2 keeps the browser's own shortcuts and right-click menu (wry turns none off, Tauri has no setting):
// F5 / Ctrl+R reloaded the whole interface, Alt+← went "back" to nothing, Ctrl+P printed the screen, Ctrl+F and F3 opened
// a find bar, F7 asked about caret browsing; the menu offered Back, Refresh, Save as, Print. A browser shortcut the page
// did not take (after the keymap and the pages, in the bubbling phase: a key bound in Options › Keymap still works) is
// refused, and the menu shows only in a text field or on selected text (Cut, Copy, Paste).
const BROWSER_KEYS = new Set(['F3', 'Shift+F3', 'F5', 'Shift+F5', 'Mod+F5', 'F7', 'Mod+R', 'Shift+Mod+R', 'Alt+Left', 'Alt+Right',
  'Mod+P', 'Shift+Mod+P', 'Mod+F', 'Mod+G', 'Shift+Mod+G', 'Mod+S', 'Mod+U', 'Mod+H', 'Mod+J', 'Shift+Mod+Delete'])
function guardBrowserKeys() {
  window.addEventListener('keydown', (e) => {
    if (e.defaultPrevented) return
    const c = comboOf(e)
    if ((c && BROWSER_KEYS.has(c)) || e.key === 'BrowserBack' || e.key === 'BrowserForward' || e.key === 'BrowserRefresh') e.preventDefault()
  })
  window.addEventListener('contextmenu', (e) => {
    if (e.defaultPrevented) return
    const t = e.target as HTMLElement | null
    const editable = !!t?.closest?.('input, textarea, [contenteditable=""], [contenteditable="true"]')
    if (!editable && !(window.getSelection()?.toString() ?? '')) e.preventDefault()
  })
}

export function installKeymap() {
  if (installed) return
  installed = true
  window.addEventListener('keydown', (e) => {
    if (paused || e.defaultPrevented) return
    const c = comboOf(e)
    if (!c) return
    const km = saved()
    const id = actionOf(c, km)
    if (!id || menuKey(id, km) === c) return   // the menu bar runs that one
    if (run(id)) e.preventDefault()
  })
  if (inTauri && /Windows/.test(navigator.userAgent)) guardBrowserKeys()
  // the menu: its items' ids; "close-pane" is Quit while the window is split (Rust quits otherwise)
  on<{ id: string }>('app.menu', ({ id }) => { run(MENU_ACTION[id] ?? id) })
  syncMenu()
}
