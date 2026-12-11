// The background daemon on iOS (src-tauri/crates/dw-daemon): no process may stay, so the app asks iOS for background
// refreshes (BGAppRefreshTask, ~30 s each, when iOS decides: it learns when the app is used). Each one runs a Rust
// refresh pass, then tells iOS it is done. Built with DWPlatformIOS.swift by build.rs into the same static library.
//
//   dw_ios_bg_register(run)     registers the task (before the app finishes launching: top of run() in src/lib.rs) and
//                               the Rust callback; run(token) is called on a background queue, Rust answers with
//                               dw_ios_bg_done(token, ok) from any thread
//   dw_ios_bg_schedule(on)      asks for the next refresh (on; again each time the app goes to the background and after
//                               each run) or cancels it (off)
//   dw_ios_on_background(save)  save() called on a background queue each time the app goes to the background, within a
//                               background task (iOS may end a suspended app without notice: what Rust keeps in memory
//                               is written then)
//
// Info.plist (gen/apple/project.yml): UIBackgroundModes [fetch], BGTaskSchedulerPermittedIdentifiers [the id below].
import BackgroundTasks
import Foundation
import UIKit

private let dwBgId = "com.deepwater-terminal.Deepwater.refresh"
private let dwBgLock = NSLock()
private var dwBgOn = true
private var dwBgNext: UInt64 = 1
private var dwBgTasks: [UInt64: BGTask] = [:]

private func dwBgSubmit() {
  dwBgLock.lock()
  let on = dwBgOn
  dwBgLock.unlock()
  guard on else { return }
  let r = BGAppRefreshTaskRequest(identifier: dwBgId)
  // not sooner than 30 minutes; iOS picks the moment
  r.earliestBeginDate = Date(timeIntervalSinceNow: 30 * 60)
  do {
    try BGTaskScheduler.shared.submit(r)
  } catch {
    NSLog("[daemon] background refresh not scheduled: \(error)")
  }
}

@_cdecl("dw_ios_bg_register")
public func dwIosBgRegister(_ run: @escaping @convention(c) (UInt64) -> Void) {
  let ok = BGTaskScheduler.shared.register(forTaskWithIdentifier: dwBgId, using: nil) { task in
    dwBgSubmit()  // the next one asked first: a run cut short still leaves one planned
    dwBgLock.lock()
    let token = dwBgNext
    dwBgNext += 1
    dwBgTasks[token] = task
    dwBgLock.unlock()
    // iOS ends the time it granted: done now (Rust's late answer finds nothing)
    task.expirationHandler = { dwIosBgDone(token, false) }
    run(token)
  }
  if !ok { NSLog("[daemon] background refresh not registered (Info.plist identifiers?)") }
  NotificationCenter.default.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: nil) { _ in
    dwBgSubmit()
  }
}

/// The background task's id, set on the main thread and ended there (once).
private final class DWSaveTask {
  var id: UIBackgroundTaskIdentifier = .invalid
  func end() {
    if id != .invalid {
      UIApplication.shared.endBackgroundTask(id)
      id = .invalid
    }
  }
}

@_cdecl("dw_ios_on_background")
public func dwIosOnBackground(_ save: @escaping @convention(c) () -> Void) {
  NotificationCenter.default.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { _ in
    let task = DWSaveTask()
    task.id = UIApplication.shared.beginBackgroundTask(withName: "deepwater-save") { task.end() }
    DispatchQueue.global(qos: .userInitiated).async {
      save()
      DispatchQueue.main.async { task.end() }
    }
  }
}

@_cdecl("dw_ios_bg_done")
public func dwIosBgDone(_ token: UInt64, _ ok: Bool) {
  dwBgLock.lock()
  let task = dwBgTasks.removeValue(forKey: token)
  dwBgLock.unlock()
  task?.setTaskCompleted(success: ok)
}

@_cdecl("dw_ios_bg_schedule")
public func dwIosBgSchedule(_ on: Bool) {
  dwBgLock.lock()
  dwBgOn = on
  dwBgLock.unlock()
  if on {
    dwBgSubmit()
  } else {
    BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: dwBgId)
  }
}
