// System notifications, an app-level service (tauri-plugin-notification). Any page can call notify(); Rust services
// (dw-app alerts) send the event `app.notify` {title, body, page, warning, sound}, shown here by the app shell (on phones
// they show their own from Rust, as the page is paused in the background). Outside Tauri (the dev bridge in a browser) a
// notification is only logged.
//   import { notify } from '../shell/notify'; notify('USD · CPI m/m: 0.3%', 'Forecast 0.2%', 'news/calendar')
import { inTauri } from '../core/ipc'

const isAndroid = typeof navigator !== 'undefined' && /Android/.test(navigator.userAgent)
// The permission (Android 13+, iOS, macOS): asked only while the window is on screen (a request from the background has
// no window to show it in, and its refusal was kept for the whole session). Once granted it is kept; a refusal is checked
// again each time (the user may allow it later in the system's settings). On phones the alerts' notifications are shown
// from Rust (src-tauri/src/lib.rs native_alert), which never asks: askNotifications is how they get the permission.
let granted = false
async function permission(ask: boolean): Promise<boolean> {
  if (granted) return true
  const n = await import('@tauri-apps/plugin-notification')
  granted = await n.isPermissionGranted()
  if (!granted && ask && document.visibilityState === 'visible') granted = (await n.requestPermission()) === 'granted'
  return granted
}

/** Asks for the permission to notify, if not granted yet and the window is on screen: when an alert is turned on or
 *  tried in Options, and at a phone's first launch (alerts are on by default). */
export async function askNotifications(): Promise<boolean> {
  if (!inTauri) return true
  try { return await permission(true) } catch (e) { console.warn('[notify] permission', e); return false }
}

export async function notify(title: string, body: string, page = '', opts: { sound?: boolean; warning?: boolean } = {}) {
  if (!inTauri) { console.info('[notify]', title, '|', body, '|', page); return }
  try {
    if (!(await permission(true))) return
    const n = await import('@tauri-apps/plugin-notification')
    n.sendNotification({ title, body: body || ' ', sound: opts.sound === false ? undefined : 'default', extra: page ? { page } : undefined,
      // Android: the status bar's small icon, the globe (gen/android/app/src/main/res/drawable/ic_stat_deepwater.xml)
      icon: isAndroid ? 'ic_stat_deepwater' : undefined })
  } catch (e) { console.warn('[notify]', e) }
}
