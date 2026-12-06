// dw-app: data check (watchdog), alerts, backup, updates, background freshness (crates/dw-app/src/lib.rs).
import { call } from '../core/ipc'

export type IssueKind = 'network' | 'source' | 'figure' | 'odds' | 'result'
export interface Issue { kind: IssueKind; key: string; title: string; detail: string; since: number; page: string }
/** The economy domain's key figures, passed through when it provides `checks.items`. */
export interface Figures { available: boolean; items: any[]; summary: any }
export type UpdateState = 'idle' | 'checking' | 'upToDate' | 'available' | 'downloading' | 'installing' | 'failed' | 'off'
export interface Release { version: string; tag: string; name: string; notes: string; page: string; assetName: string; size: number; published: number | null }
export interface UpdateStatus {
  state: UpdateState; current: string; latest: Release; error: string; progress: number; lastCheck: number | null
  canInstallItself: boolean; os: string
}
export interface BackupStatus { running: boolean; error: string; last: number | null; folder: string }
export interface AlertSettings { results: boolean; problems: boolean; sound: boolean }

export const issues = () => call<Issue[]>('checks.issues')
export const figures = () => call<Figures>('checks.figures')
export const alertsGet = () => call<AlertSettings>('alerts.get')
export const alertsSet = (kind: 'results' | 'problems' | 'sound', on: boolean) => call('alerts.set', { kind, on })
export const alertsTry = () => call('alerts.try')
export const backupStatus = () => call<BackupStatus>('backup.status')
export const backupRun = () => call<BackupStatus>('backup.run')
export const backupFolder = () => call<string>('backup.folder')
export const updateStatus = () => call<UpdateStatus>('update.status')
export const updateCheck = () => call('update.check')
export const updateInstall = () => call('update.install')
export const backgroundGet = () => call<boolean>('background.get')
export const backgroundSet = (on: boolean) => call('background.set', { on })
/** The background daemon (crates/dw-daemon): data kept fresh while the app is closed. */
export interface DaemonState {
  enabled: boolean
  /** how the OS runs it: "launchagent" | "run-key" | "autostart" | "ios-background" | "android-work" */
  mode: string
  installed: boolean
  /** <data>/daemon-status.json: {last, running, started, stopped, reason, jobs, pass} or null */
  status: { last?: string; running?: boolean; reason?: string } | null
}
export const daemonStatus = () => call<DaemonState>('daemon.status')
export const daemonSetEnabled = (on: boolean) => call<DaemonState>('daemon.setEnabled', { on })
/** A system notification through the app shell (a test profile only logs it, as in the Qt app). */
export const notifyApp = (title: string, body: string, page = '', warning = false) => call('app.notify', { title, body, page, warning })
