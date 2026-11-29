// System notifications, an app-level service (tauri-plugin-notification). Any page can call notify(); Rust services
// (dw-app alerts) send the event `app.notify` {title, body, page, warning, sound}, shown here by the app shell. Outside
// Tauri (the dev bridge in a browser) a notification is only logged.
//   import { notify } from '../shell/notify'; notify('USD · CPI m/m: 0.3%', 'Forecast 0.2%', 'news/calendar')
import { inTauri } from '../core/ipc'

const isAndroid = typeof navigator !== 'undefined' && /Android/.test(navigator.userAgent)
let granted: boolean | null = null
async function permission(): Promise<boolean> {
  if (granted !== null) return granted
  const n = await import('@tauri-apps/plugin-notification')
  granted = await n.isPermissionGranted()
  if (!granted) granted = (await n.requestPermission()) === 'granted'
  return granted
}

export async function notify(title: string, body: string, page = '', opts: { sound?: boolean; warning?: boolean } = {}) {
  if (!inTauri) { console.info('[notify]', title, '|', body, '|', page); return }
  try {
    if (!(await permission())) return
    const n = await import('@tauri-apps/plugin-notification')
    n.sendNotification({ title, body: body || ' ', sound: opts.sound === false ? undefined : 'default', extra: page ? { page } : undefined,
      // Android: the status bar's small icon, the globe (gen/android/app/src/main/res/drawable/ic_stat_deepwater.xml)
      icon: isAndroid ? 'ic_stat_deepwater' : undefined })
  } catch (e) { console.warn('[notify]', e) }
}
