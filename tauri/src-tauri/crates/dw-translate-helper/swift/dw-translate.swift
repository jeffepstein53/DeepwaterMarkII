// dw-translate: on-device translation helper for Deepwater (Apple Translation framework). The Qt app's
// src/news/translate/dw-translate.swift, same protocol; built for macOS 15 and later, it translates on macOS 26 and
// later (TranslationSession(installedSource:target:) outside SwiftUI) and answers "unsupported" on earlier systems.
//
//   dw-translate <source> <target>        e.g. dw-translate en fr
//
// Protocol (one JSON object per line, UTF-8):
//   first output line   {"status":"installed"|"supported"|"unsupported"}
//                       "supported" = the language pack is not downloaded (System Settings › General ›
//                       Language & Region › Translation Languages); nothing is translated then.
//   input line          {"id":7,"text":"The Fed holds rates"}
//   output line         {"id":7,"text":"La Fed maintient ses taux"}   or   {"id":7,"error":"…"}
// Everything runs on device; no text leaves the Mac.
import Foundation
import Translation

func emit(_ obj: [String: Any]) {
  if let d = try? JSONSerialization.data(withJSONObject: obj), var s = String(data: d, encoding: .utf8) {
    s += "\n"
    FileHandle.standardOutput.write(s.data(using: .utf8)!)
  }
}

func request(_ line: String) -> (Int, String)? {
  guard let data = line.data(using: .utf8),
        let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
        let id = obj["id"] as? Int, let text = obj["text"] as? String else { return nil }
  return (id, text)
}

// Every request answered with an error (no translator on this system).
func refuseAll(_ why: String) async {
  do {
    for try await line in FileHandle.standardInput.bytes.lines {
      if let (id, _) = request(line) { emit(["id": id, "error": why]) }
    }
  } catch {}
}

@available(macOS 26.0, *)
func serve(_ src: Locale.Language, _ dst: Locale.Language, _ status: LanguageAvailability.Status) async {
  let session: TranslationSession? = status == .installed ? TranslationSession(installedSource: src, target: dst) : nil
  do {
    for try await line in FileHandle.standardInput.bytes.lines {
      guard let (id, text) = request(line) else { continue }
      guard let session else { emit(["id": id, "error": "language pack not installed"]); continue }
      do {
        let r = try await session.translate(text)
        emit(["id": id, "text": r.targetText])
      } catch {
        emit(["id": id, "error": "\(error)"])
      }
    }
  } catch {}
}

@main struct Main {
  static func main() async {
    let args = CommandLine.arguments
    let src = Locale.Language(identifier: args.count > 1 ? args[1] : "en")
    let dst = Locale.Language(identifier: args.count > 2 ? args[2] : "fr")
    guard #available(macOS 26.0, *) else {
      emit(["status": "unsupported"])
      await refuseAll("needs macOS 26")
      return
    }
    let status = await LanguageAvailability().status(from: src, to: dst)
    switch status {
    case .installed: emit(["status": "installed"])
    case .supported: emit(["status": "supported"])
    default: emit(["status": "unsupported"])
    }
    await serve(src, dst, status)
  }
}
