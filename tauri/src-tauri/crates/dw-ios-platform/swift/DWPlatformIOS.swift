// The iOS system sheets Deepwater uses (the Qt app's src/banks/Pdf.mm print() under TARGET_OS_IPHONE, and
// QDesktopServices::openUrl for a local file): built by build.rs into a static library linked into the app.
//
//   dw_ios_print(path)     the system print sheet for a file (AirPrint, or Save to Files as PDF); nothing when iOS
//                          cannot print it
//   dw_ios_preview(path)   the file in the system viewer (Quick Look), with its Share / Open in… button
//
// Both are called from any thread and run on the main one (true: the file exists and the sheet was asked for). On an
// iPad a sheet must point at something: the middle of the key window's view.
import Foundation
import UIKit

// The app's window, made the key one: the system sheets present on the key window, and the Tauri window is not marked
// key (measured on the simulator: the print sheet did not show until it was).
@MainActor private func dwWindow() -> UIWindow? {
  let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
  let all = scenes.flatMap { $0.windows } + UIApplication.shared.windows
  guard let w = all.first(where: { $0.isKeyWindow }) ?? all.first(where: { !$0.isHidden && $0.rootViewController != nil }) ?? all.first
  else { return nil }
  if !w.isKeyWindow { w.makeKey() }
  return w
}

@MainActor private func dwKeyView() -> UIView? {
  guard let w = dwWindow() else { return nil }
  return w.rootViewController?.view ?? w
}

@MainActor private func dwTopController() -> UIViewController? {
  var c = dwKeyView()?.window?.rootViewController
  while let p = c?.presentedViewController { c = p }
  return c
}

@_cdecl("dw_ios_print")
public func dwIosPrint(_ path: UnsafePointer<CChar>) -> Bool {
  let url = URL(fileURLWithPath: String(cString: path))
  guard FileManager.default.fileExists(atPath: url.path) else { return false }
  Task { @MainActor in
    guard UIPrintInteractionController.canPrint(url) else { return }
    let pc = UIPrintInteractionController.shared
    let info = UIPrintInfo.printInfo()
    info.outputType = .general
    info.jobName = url.lastPathComponent
    pc.printInfo = info
    pc.printingItem = url
    let view = dwKeyView()
    if UIDevice.current.userInterfaceIdiom == .pad, let view {
      let b = view.bounds
      pc.present(from: CGRect(x: b.midX, y: b.midY, width: 1, height: 1), in: view, animated: true, completionHandler: nil)
    } else {
      pc.present(animated: true, completionHandler: nil)
    }
  }
  return true
}

@MainActor private final class DWPreviewDelegate: NSObject, @preconcurrency UIDocumentInteractionControllerDelegate {
  static let shared = DWPreviewDelegate()
  var controller: UIDocumentInteractionController?
  func documentInteractionControllerViewControllerForPreview(_ c: UIDocumentInteractionController) -> UIViewController {
    return dwTopController() ?? UIViewController()
  }
  func documentInteractionControllerDidEndPreview(_ c: UIDocumentInteractionController) { controller = nil }
}

@_cdecl("dw_ios_preview")
public func dwIosPreview(_ path: UnsafePointer<CChar>) -> Bool {
  let url = URL(fileURLWithPath: String(cString: path))
  guard FileManager.default.fileExists(atPath: url.path) else { return false }
  Task { @MainActor in
    let c = UIDocumentInteractionController(url: url)
    c.delegate = DWPreviewDelegate.shared
    DWPreviewDelegate.shared.controller = c   // kept while it shows
    if !c.presentPreview(animated: true), let view = dwKeyView() {
      let b = view.bounds
      c.presentOptionsMenu(from: CGRect(x: b.midX, y: b.midY, width: 1, height: 1), in: view, animated: true)
    }
  }
  return true
}
