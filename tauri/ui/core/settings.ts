// Preferences (Rust owns the file: dw_core::settings). A snapshot is loaded before the first render (main.tsx), so reads
// are synchronous; writes update the snapshot at once and are saved by Rust. Keys use dots: `<tab>.<page>.<name>`.
// API keys (`keys.*`) are never readable here: `call('sources.setKey', {name, value})`, `call('sources.hasKey', {id})`.
import { useSyncExternalStore } from 'react'
import { call, on } from './ipc'

let snap: Record<string, unknown> = {}
const subs = new Set<() => void>()
const notify = () => subs.forEach((f) => f())

// A value as text, object keys sorted: Rust's map (serde_json, no preserve_order) echoes an object's keys sorted.
const canon = (v: unknown): string => JSON.stringify(v ?? null, (_k, x) =>
  x && typeof x === 'object' && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))) : x)

// This window's writes not echoed yet, per key, in order: the echo of an older one must not undo a newer one (a page
// writing a key twice in a row). Rust announces a change only (a write of the value it holds has no echo): such an entry
// is passed over by a later echo, or forgotten after PENDING_MS.
const pending = new Map<string, { v: string; t: number }[]>()
const PENDING_MS = 5000
function noted(key: string, value: unknown): () => void {
  const p = { v: canon(value), t: performance.now() }
  const q = pending.get(key) ?? []
  q.push(p)
  pending.set(key, q)
  return () => { const i = q.indexOf(p); if (i >= 0) q.splice(i, 1); if (!q.length && pending.get(key) === q) pending.delete(key) }
}
/** Whether an event is the echo of this window's write with a newer one of it still to come (the snapshot holds that one). */
function olderEcho(key: string, c: string): boolean {
  const q = pending.get(key)
  if (!q) return false
  const now = performance.now()
  while (q.length && now - q[0].t > PENDING_MS) q.shift()
  // this write's echo: it and the ones before it (never echoed) are done
  const i = q.findIndex((p) => p.v === c)
  if (i >= 0) q.splice(0, i + 1)
  if (!q.length) { pending.delete(key); return false }
  return i >= 0
}

export async function loadSettings() {
  try { snap = await call('settings.snapshot') } catch (e) { console.error('[settings]', e); snap = {} }
  on<{ key: string; value?: unknown }>('settings', async (e) => {
    const key = e.key
    if (key.startsWith('keys.') || key.startsWith('secret.') || key === 'positioning.myfxbookEmail' || key === 'positioning.myfxbookSession') return // secrets: settings.get refuses them (dw-core is_secret)
    try {
      // the event carries the new value (null: removed); older events without it are read back
      const v = 'value' in e ? (e.value ?? undefined) : await call('settings.get', { key })
      const c = canon(v)
      if (olderEcho(key, c)) return
      // the echo of this window's own change (an equal list or object) is not a change: no re-render
      if (snap[key] === v || canon(snap[key]) === c) return
      // French changed from elsewhere: its texts (a chunk of their own, i18n.ts) are loaded before the pages re-mount
      if (key === 'ui.language' && v === 'fr') await (await import('./i18n')).loadFrench()
      snap = { ...snap, [key]: v }
      notify()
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
  const done = noted(key, value)
  call('settings.set', { key, value: value ?? null }).catch((e) => { done(); console.error('[settings] set', key, e) })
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
  const done = Object.entries(sent).map(([k, v]) => noted(k, v))
  call('settings.setMany', { values: sent }).catch((e) => { done.forEach((f) => f()); console.error('[settings] setMany', e) })
}

/** A preference as React state: [value, setValue]. */
export function useSetting<T>(key: string, def: T): [T, (v: T) => void] {
  const v = useSyncExternalStore((cb) => { subs.add(cb); return () => { subs.delete(cb) } }, () => snap[key])
  return [v === undefined || v === null ? def : (v as T), (x: T) => set(key, x)]
}
