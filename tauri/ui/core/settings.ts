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
  on<{ key: string; value?: unknown }>('settings', async (e) => {
    const key = e.key
    if (key.startsWith('keys.') || key.startsWith('secret.') || key === 'positioning.myfxbookEmail' || key === 'positioning.myfxbookSession') return // secrets: settings.get refuses them (dw-core is_secret)
    try {
      // the event carries the new value (null: removed); older events without it are read back
      const v = 'value' in e ? (e.value ?? undefined) : await call('settings.get', { key })
      // French changed from elsewhere: its texts (a chunk of their own, i18n.ts) are loaded before the pages re-mount
      if (key === 'ui.language' && v === 'fr' && snap[key] !== v) await (await import('./i18n')).loadFrench()
      // the echo of this window's own change (an equal list or object) is not a change: no re-render
      const same = snap[key] === v || (typeof v === 'object' && v !== null && JSON.stringify(snap[key]) === JSON.stringify(v))
      if (!same) { snap = { ...snap, [key]: v }; notify() }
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

/** Several preferences at once (null removes): one notification here, one write of the file in Rust. */
export function setMany(values: Record<string, unknown>) {
  const next = { ...snap }
  const sent: Record<string, unknown> = {}
  for (const [k, v] of Object.entries(values)) {
    if (v === undefined || v === null) { delete next[k]; sent[k] = null } else { next[k] = v; sent[k] = v }
  }
  snap = next
  notify()
  call('settings.setMany', { values: sent }).catch((e) => console.error('[settings] setMany', e))
}

/** A preference as React state: [value, setValue]. */
export function useSetting<T>(key: string, def: T): [T, (v: T) => void] {
  const v = useSyncExternalStore((cb) => { subs.add(cb); return () => { subs.delete(cb) } }, () => snap[key])
  return [v === undefined || v === null ? def : (v as T), (x: T) => set(key, x)]
}
