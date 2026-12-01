// Preferences (Rust owns the file: dw_core::settings). A snapshot is loaded before the first render (main.tsx), so reads
// are synchronous; writes update the snapshot at once and are saved by Rust. Keys use dots: `<tab>.<page>.<name>`.
// API keys (`keys.*`) are never readable here: `call('sources.setKey', {name, value})`, `call('sources.hasKey', {id})`.
import { useSyncExternalStore } from 'react'
import { call, on } from './ipc'

let snap: Record<string, unknown> = {}
const subs = new Set<() => void>()
const notify = () => subs.forEach((f) => f())

export async function loadSettings() {
  try { snap = await call('settings.snapshot') } catch (e) { console.error('[settings]', e); snap = {} }
  on<{ key: string }>('settings', async ({ key }) => {
    if (key.startsWith('keys.') || key.startsWith('secret.') || key === 'positioning.myfxbookEmail' || key === 'positioning.myfxbookSession') return // secrets: settings.get refuses them (dw-core is_secret)
    try {
      const v = await call('settings.get', { key })
      // French changed from elsewhere: its texts (a chunk of their own, i18n.ts) are loaded before the pages re-mount
      if (key === 'ui.language' && v === 'fr' && snap[key] !== v) await (await import('./i18n')).loadFrench()
      if (snap[key] !== v) { snap = { ...snap, [key]: v }; notify() }
    } catch { /* ignore */ }
  })
}

export function get<T = unknown>(key: string, def: T): T {
  const v = snap[key]
  return v === undefined || v === null ? def : (v as T)
}

export function set(key: string, value: unknown) {
  snap = { ...snap, [key]: value }
  if (value === undefined || value === null) delete snap[key]
  notify()
  call('settings.set', { key, value: value ?? null }).catch((e) => console.error('[settings] set', key, e))
}

export function remove(key: string) { set(key, null) }

/** A preference as React state: [value, setValue]. */
export function useSetting<T>(key: string, def: T): [T, (v: T) => void] {
  const v = useSyncExternalStore((cb) => { subs.add(cb); return () => { subs.delete(cb) } }, () => snap[key])
  return [v === undefined || v === null ? def : (v as T), (x: T) => set(key, x)]
}
