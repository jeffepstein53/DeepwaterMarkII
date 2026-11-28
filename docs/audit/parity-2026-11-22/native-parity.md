# Deepwater native parity audit: macOS / Windows / iOS (v0.3.0, main @ 2e4b460)

Read-only audit from the code, the CMake files, the two workflows, and the v0.3.0 release run (45065212704, all jobs green). Nothing was built or launched. ✅ means the same behaviour as macOS, ⚠️ means degraded, ❌ means missing. Paths are relative to <deepwater>.

How the split works: one executable built from every `src/**/*.cpp` (CMakeLists.txt:25). The platforms differ in five ways:
- **The process stand-in.** `dw::Process` (src/core/Process.h:14-68) is QProcess on desktop. On iOS it is a stand-in whose `start()` always emits FailedToStart.
- **Three Objective-C++ files** (Pdf.mm, Ocr.mm, NativeTv.mm) are compiled on Apple only (CMakeLists.txt:26-36). iOS drops NativeTv.mm (:28-30). Windows gets the empty stubs in src/platform/NonApple.cpp:4-19 and src/pages/news/squawk/NativeTvStub.cpp:5.
- **Two helper programs.** `deepwater-llm` (llama.cpp) is built everywhere except iOS (CMakeLists.txt:172-195). `dw-translate` (Swift, Apple Translation) is built on macOS only (CMakeLists.txt:155-167).
- **Platform `#if` blocks** in about 25 files (listed in the table).
- **Packaging** (CMakeLists.txt:135-153 and 208-241, cmake/MacDist.cmake, .github/workflows/*.yml).

## 1. Feature × platform

### App level

| Feature | macOS | Windows | iOS | Proof |
|---|---|---|---|---|
| All 10 tabs and their sub-tabs present | ✅ | ✅ | ✅ | src/app/Pages.cpp has no platform `#if`. |
| Window size | ✅ min 640x480 | ✅ same | ⚠️ full screen, min lifted | src/app/MainWindow.cpp:35-41 |
| Phone layout (hamburger NavDrawer, `ui::compact`) | ✅ when the window is narrow | ✅ same | ⚠️ every page except **Charts**, which keeps the desktop layout on a phone | src/ui/Touch.h:12-16. No `ui::compact` in src/pages/charts. docs/STATUS.md:790 says "Charts (group 5) remains". |
| Touch input | n/a | n/a | ⚠️ finger scrolling and tap-vs-scroll handling only. No pinch gesture anywhere, so wheel zoom (45 files with `wheelEvent`) has no touch equivalent. Hover tooltips (67 files) and right-click menus (CandleChart, MacroPage, Landscape, MacroCube) cannot be reached with a finger. | src/ui/Touch.cpp:17-41 and :129. A grep for QPinchGesture/QTouchEvent finds nothing. |
| Menu bar: Settings, View › Zoom, Help | ✅ cocoa menus | ⚠️ no menu bar; the gear, F1 and shortcuts do the same | ⚠️ gear and `?` only | src/app/MainWindow.cpp:67, :71, :91 (`platformName()=="cocoa"`) |
| Interface zoom 50-150 % (restarts the app) | ✅ | ✅ | ❌ no zoom actions, no restart button, QT_SCALE_FACTOR never set | src/app/Zoom.cpp:22-26 and :30-38, MainWindow.cpp:69-84, OptionsDialog.cpp:87-89 |
| Shortcut Ctrl/⌘+0 | ⚠️ | ⚠️ | n/a | Bound twice on every desktop: "Actual size" (MainWindow.cpp:82) and the 10th tab, Sources (MainWindow.cpp:94-96). Qt treats that as ambiguous, so probably neither fires. Same on both desktops, so not a parity gap, but a bug. |
| Themes, EN/FR interface, embedded fonts, Help window | ✅ | ✅ | ✅ | resources/ embedded (CMakeLists.txt:99-111), fonts loaded by src/ui/Theme.cpp:274. Help text says "⌘" and tells Windows users to read Ctrl (resources/help/en/start.md:31). |
| Update check (GitHub + ntfy WebSocket) | ✅ | ✅ | ✅ | src/app/Updater.cpp:93-160. Asset suffixes are chosen at :52-62 and match the v0.3.0 assets (-macos.dmg, -win64.exe, -ios.ipa). |
| Self-install of an update | ✅ dmg mounted, version checked, app swapped, relaunched | ⚠️ silent NSIS run with a UAC prompt. Always installs to `%ProgramFiles%\Deepwater` and starts that copy, so a user of the **.zip** gets an installed copy and the zip folder stays old. | ❌ opens the release page (impossible on iOS) | Updater.cpp:64-70, :185-188, :244-253, :255-348, :350-366 |
| `--mcp-stdio` (Deepwater as an MCP server for Claude Code / Desktop) | ✅ | ✅ in code: binary stdio (McpBridge.cpp:81-85), Claude Desktop config at `%APPDATA%\Claude` (:154-156) | ❌ | src/main.cpp:63-65 (`#ifndef Q_OS_IOS`). Windows is untested end to end (§4). |
| Register in Claude Code (`claude mcp add`) and Claude Desktop | ✅ | ✅ code path exists | ❌ "Not available on this device" | src/ai/McpBridge.cpp:112-135 and :137-147 |
| In-app MCP server (loopback, token) | ✅ | ✅ | ⚠️ listens, but nothing on the phone can use it | src/ai/McpServer.cpp:79-97 |
| Charts local HTTP API (127.0.0.1:3777) | ✅ | ✅ | ⚠️ listens but is useless on a phone; `/api/health` reports `platform: "linux"` | src/charts/data/ApiServer.cpp:526-532 (no iOS branch), :654 |
| System notifications (Charts alerts, Big Trades) | ✅ through `osascript display notification` | ❌ in-app toast and beep only | ❌ toast only (no child process; no UNUserNotification) | src/pages/charts/ChartsApp.cpp:1915-1925 |
| Alert webhooks (Discord, Slack, Telegram, custom) | ✅ | ✅ | ⚠️ only while the app is in the foreground. No background mode and no Info.plist of its own. | src/charts/data/Alerts.cpp:27-45. No `applicationStateChanged` or `UIBackgroundModes` anywhere. |
| Settings and API keys storage | ✅ QSettings (plist) | ✅ QSettings (registry) | ✅ QSettings (plist) | src/core/Settings.cpp:7-13. Plain storage everywhere, no Keychain, so consistent. |
| Background page preload (+100 MB) | ✅ | ✅ | ⚠️ same preload on a phone, a memory-pressure risk that was not measured | src/app/MainWindow.cpp:114. Only DW_NO_PRELOAD turns it off. |
| Folder and file openers (`QDesktopServices::openUrl(fromLocalFile)`) | ✅ Finder | ✅ Explorer | ⚠️ "show folder" buttons probably do nothing | AiModelsPage.cpp:165, :554; MlPage.cpp:1286; TrDialogs.cpp:480; PdfPanel.cpp:448 |
| File pickers (Tester CSV, ML CSV, Track record import and bridge folders, Charts export, PDF save) | ✅ | ✅ | ⚠️ could not be established (§4) | Tester.cpp:377, MlPage.cpp:1249, TrDialogs.cpp:387/469/476, Format.cpp:86, PdfPanel.cpp:504 |

### Global, News, Economy, Positioning, Market

| Feature | macOS | Windows | iOS | Proof |
|---|---|---|---|---|
| Global: Overview, Session recap, Market hours (data, map, tape, gauges) | ✅ | ✅ | ✅ phone layout | No platform code. All network, through Qt. |
| Global Overview and News Feed: **EN/FR headline translation** | ✅ `dw-translate` (Apple Translation, macOS 26+) | ❌ always "FR UNAVAILABLE". The state text says the helper is "missing from the app", which is misleading. It also looks for `dw-translate` without `.exe`. | ❌ same message | src/news/Translate.cpp:73-74, :56-66; CMakeLists.txt:155-167. Help says "on this Mac" (resources/help/en/global.md:23, news.md:66, :154). |
| News: Calendar, Feed, Squawk wire | ✅ | ✅ | ✅ | No platform code. |
| News Squawk: **live YouTube TV player** | ✅ WKWebView in an NSView | ❌ "needs the system web view (macOS for now). Use Open on YouTube" | ❌ same message (NativeTv.mm excluded) | src/pages/news/squawk/NativeTvStub.cpp:5-16, TvPane.cpp:125, :206; CMakeLists.txt:28-30 |
| News Bank research: notes, globe, registry, podcasts and videos (open in the browser) | ✅ | ✅ | ✅ | BankResearchPage.cpp:168 |
| News Bank research: **PDF reader** (pages, thumbnails, zoom) | ✅ CoreGraphics and PDFKit | ❌ `info()` and `render()` return nothing, so every PDF shows **"THIS FILE IS NOT A READABLE PDF"** (misleading). Save and "open in default viewer" still work. | ✅ same Pdf.mm code (CoreGraphics and PDFKit exist on iOS) | src/platform/NonApple.cpp:8-13, PdfPanel.cpp:72-74, src/banks/Pdf.mm |
| News Bank research: Print | ✅ NSPrintOperation | ❌ `print()` returns false | ❌ `print()` returns false | Pdf.mm:87-91, NonApple.cpp:12 |
| Economy Macro (globe, registry, Asset File) | ✅ | ✅ | ✅ phone layout and finger scrolling | MacroPage.cpp:90-95 |
| Economy Rates: **RBA / RBNZ market-implied probabilities** (FinancialJuice pictures read by OCR) | ✅ Vision | ❌ OCR returns nothing, so the bank shows "picture rejected". Other banks are unaffected. | ✅ Vision is linked on iOS (CMakeLists.txt:86) | src/macro/CentralBanksMore.cpp:459, NonApple.cpp:15-17, src/macro/Ocr.mm |
| Positioning: Retail, COT, Bank positioning, Risk sentiment | ✅ | ✅ | ✅ phone layout | No platform code. |
| Market: Watch, Seasonality, Fundamental and Technical heatmaps, Liquidity | ✅ | ✅ | ✅ phone layout; the Liquidity instrument list uses finger scrolling | liquidity/InstrumentPicker.cpp:65-71 |

### Charts

| Feature | macOS | Windows | iOS | Proof |
|---|---|---|---|---|
| Charts, indicators, drawings, footprint, Big Trades, depth and liquidation heatmaps, SMC, navigator, replay, paper trading, screener, tester | ✅ | ✅ same code. The `-ffp-contract=off` flag is skipped on MSVC (CMakeLists.txt:50-52), but MSVC does not contract by default. | ⚠️ works, but **desktop layout on a phone** and no pinch zoom | No `ui::compact` in src/pages/charts. ChartsApp.cpp:259 only compacts the top bar. |
| Custom JS indicators and **Pine Script** (QuickJS + PineTS, in-process) | ✅ | ✅ (Windows stack bounds at JsStack.cpp:24-27) | ✅ interpreter only, no JIT, allowed on iOS | src/charts/core/JsStack.cpp:21-36, CustomJs.cpp, CMakeLists.txt:41, :112. No Node sidecar exists in this tree. |
| Alerts: system notification | ✅ | ❌ | ❌ | See App level. |
| Local API (quant-terminal routes) | ✅ | ✅ | ⚠️ | See App level. |

### Account

| Feature | macOS | Windows | iOS | Proof |
|---|---|---|---|---|
| Track record, Risk calculator | ✅ | ✅ | ✅ phone layout | RiskCalculatorPage.cpp:182-187 |
| MetaTrader bridge sync (auto-found folders) | ✅ MT4/MT5 Wine prefixes + ~/Documents/Deepwater | ✅ `%APPDATA%\MetaQuotes\Terminal\Common\Files` (native MT) | ⚠️ only the app's own Documents/Deepwater, which the user cannot fill: no UIFileSharingEnabled, and no MetaTrader terminal on iOS | src/account/BridgeSync.cpp:105-124 |
| Export the bridge EA sources, import statements | ✅ | ✅ | ⚠️ depends on file dialogs (§4) | TrDialogs.cpp:387-480 |

### Data

| Feature | macOS | Windows | iOS | Proof |
|---|---|---|---|---|
| Macro data: chains, tables, views | ✅ | ✅ | ✅ phone layout | |
| Macro data: **3D Landscape and Cube** (OpenGL) | ✅ GL 3.3 core | ✅ desktop GL (opengl32 linked, CMakeLists.txt:63) | ❌ **very likely blank on iOS**: the shaders are `#version 330 core`, which GLES 3 rejects (it needs `300 es` plus precision qualifiers). On failure `init()` returns false and paintGL only clears the background. | src/pages/data/Gl3d.cpp:7, :38, :71-74; Landscape.cpp:74, :120-125; MacroCube.cpp:86, :103-108; main.cpp:49 (no GL format on iOS). STATUS.md:748 says "GL pages not checked". |
| Technical data (market.sqlite, Dukascopy LZMA, Binance archives via miniz, ArchiveCollector) | ✅ | ✅ | ⚠️ same code, but collection stops whenever the app is in the background (iOS suspends it) | lzma and miniz are built for all targets (CMakeLists.txt:43-46). |

### AI

| Feature | macOS | Windows | iOS | Proof |
|---|---|---|---|---|
| LLM › Local models: search the Hub and download GGUF | ✅ | ✅ | ⚠️ downloads several GB that can never run | AiModelsPage.cpp:6-12 |
| **Run a local model** (Agents cubes, AI side panel) | ✅ Metal GPU, inside `sandbox-exec` | ⚠️ **CPU only** (no CUDA, Vulkan or DirectML set up), **not sandboxed** (ChatView warns, Help says so). The runner gets `PATH=/usr/bin:/bin` and no `SystemRoot`; it is untested whether it runs that way. ggml is built with AVX2/FMA, so CPUs without AVX2 fail. | ❌ no helper, no child process; "The model runner (deepwater-llm) is missing from the app" | CMakeLists.txt:172-195 (GGML_METAL only on APPLE, :183-186); Engine.cpp:204-208, :222-237; ChatView.cpp:575-579; ggml/CMakeLists.txt:141-166 |
| RAM gauge and "models over 75 % of RAM" warning on Agents | ✅ | ❌ `memoryTotal()` returns 0, so the gauge is hidden | ⚠️ value read but irrelevant | src/ai/Slots.cpp:123-129, AgentsPage.cpp:388, :897-900 |
| LLM › Integration: **Claude Code** in cubes (`claude -p`, data via the in-app MCP) | ✅ | ⚠️ the code finds `claude` in `~/.local/bin` or `%APPDATA%\npm` (ClaudeCode.cpp:24-42). **Cancel does not work**: `QProcess::terminate()` sends WM_CLOSE, which a console program ignores, so the answer runs on until the end (Engine.cpp:570). Stop/eject kills after 1.5 s (Engine.cpp:256, :269), so that path is fine. Never run on Windows (§4). | ❌ cannot start a process | src/ai/ClaudeCode.cpp, Engine.cpp:570 |
| Agents: evaluation protocol, activity panel, constellation, journal | ✅ | ✅ (Claude Code or a CPU local model) | ❌ no model can run | Depends on Engine. |
| **ML training** (Python + PyTorch, 5 families) | ✅ sandboxed venv | ❌ refused: "Trainings run in a sandbox that exists only on macOS for now". The Python search is also macOS-only (python.org framework and Homebrew paths, `venv/bin/python`), so the page says "no Python 3.11+ on this computer: install it from python.org", which is wrong advice on Windows. | ❌ cannot start Python; same wrong python.org advice (noted in STATUS.md:789) | src/ml/Runs.cpp:209-213, :340 (references, `__APPLE__` only); src/ml/Environment.cpp:34-51; MlPage.cpp:1314. Help (resources/help/en/ai.md:107) does not mention the limit. |
| ML compare and agent `ml_compare` | ✅ | ⚠️ works only on runs copied from a Mac | ⚠️ same | Needs runs that only macOS can make. |
| Agent tools that read data, backtest and Pine (`read_data`, footprint, order book…) | ✅ | ✅ when a model runs | ❌ no model | |

### Sources

| Feature | macOS | Windows | iOS | Proof |
|---|---|---|---|---|
| Sources list, health dots, keys, data graph, disc view | ✅ | ✅ | ✅ phone layout, tap mode | DataMapPage.cpp:446 |

## 2. Each gap: impossible, or not done

| Gap | Platform | Verdict | What it would take |
|---|---|---|---|
| Local models | iOS | Impossible as a child process (App Store rule 2.5.2, no fork/exec). **Possible in-process**. | Link llama.cpp into the app (it builds for iOS with Metal) and run it on a thread, behind the same Engine interface. Memory limits on a phone apply. |
| Local models GPU and sandbox | Windows | Not done | GPU: build ggml with Vulkan (needs the Vulkan SDK in CI) or CUDA. Sandbox: an AppContainer or a restricted token plus a job object (the Mark I history mentions AppContainer). Also give the runner a real `SystemRoot`/`PATH`. |
| Claude Code | iOS | Impossible (no CLI, no subprocess) | The only route would be the Anthropic API over HTTP, which the user has ruled out. |
| Claude Code cancel | Windows | Not done (bug) | Use `kill()` on Windows, or send `{"stop"}` over stdin, at Engine.cpp:570. |
| ML training | Windows | Not done (refused on purpose) | A Windows sandbox for python.exe (AppContainer or job object), plus Windows Python discovery (`py -3`, `%LOCALAPPDATA%\Programs\Python`) and `venv\Scripts\python.exe`. Runs.cpp also uses `/usr/bin/sandbox-exec` at :314 and :399. |
| ML training | iOS | Impossible as written (no Python, no subprocess) | Only an on-device rewrite (Core ML, or libtorch-mobile in-process), which is a separate project. Meanwhile the python.org message should be replaced. |
| EN→FR headline translation | Windows | Not done | Windows has no built-in offline translator API. It would need a bundled model (Argos, or Marian through ONNX) or a web service. |
| EN→FR headline translation | iOS | Not done, in-process possible | Apple Translation exists on iOS 18+ (TranslationSession standalone on iOS 26). Call it from Swift or Objective-C++ in-process instead of through a helper. |
| Squawk live YouTube player | iOS | Not done, possible | WKWebView exists on iOS. Host it as a UIView subview of the window (an iOS variant of NativeTv.mm). |
| Squawk live YouTube player | Windows | Not done | A WebView2 host (the NativeTv.h comment says so). Qt WebEngine was rejected (no H.264/AAC). |
| Bank research PDF reader | Windows | Not done | The Qt PDF module (PDFium, no Chromium runtime) or Windows.Data.Pdf behind banks::pdf::info/render. Meanwhile fix the misleading "NOT A READABLE PDF" message. |
| PDF print | Windows, iOS | Not done | Windows: QPrinter with rendered pages. iOS: UIPrintInteractionController. |
| RBA/RBNZ OCR | Windows | Not done | Windows.Media.Ocr (WinRT) or Tesseract behind macro::ocr::recognize. |
| System notifications | Windows | Not done | QSystemTrayIcon::showMessage, or WinRT toasts. |
| System notifications | iOS | Not done; useful only in the foreground | UNUserNotificationCenter local notifications. Real background alerts would need a server or push (impossible locally). |
| Self-update | iOS | Impossible (Apple rule) | TestFlight or the App Store; the help already says so. |
| Self-update of the zip | Windows | Not done | Detect a non-Program-Files install and say so, or update in place. |
| Interface zoom | iOS | Not done (QT_SCALE_FACTOR needs a restart, and the app cannot relaunch itself) | iOS text size, or a pinch-to-zoom per page. |
| Charts phone layout and pinch | iOS | Not done (paused by the user) | "Group 5" of the phone-layout plan, plus QPinchGesture on panes and the globe. |
| 3D views (Gl3d) | iOS | Not done, possible | GLES variants of the two shaders (`#version 300 es`, `precision highp float;`), chosen by `QOpenGLContext::isOpenGLES()`. |
| RAM gauge | Windows | Not done (trivial) | `GlobalMemoryStatusEx` in Slots::memoryTotal. |
| Background data collection and alerts | iOS | Impossible beyond short background tasks | |
| `/api/health` platform | iOS | Not done (trivial) | Add a `Q_OS_IOS` branch at ApiServer.cpp:526. |

## 3. Build and packaging

| | macOS (.dmg) | Windows (.exe NSIS + .zip) | iOS (.ipa) |
|---|---|---|---|
| CI job | release.yml `macos`, runner image **macos-26-arm64** (OS 26.7.2 in the v0.3.0 log), Qt 6.12.0 clang_64 | windows.yml, windows-2025, Qt 6.12.0 msvc2022_64, MSVC + Ninja + sccache | release.yml `ios`, macos-26, Qt 6.12.0 ios + macOS host, Xcode generator |
| Architectures | **arm64 only**. CMAKE_OSX_ARCHITECTURES is never set, so CMake builds for the runner's architecture: no Intel Macs. The "universal build" in memory was Mark I and is gone from this CMakeLists. The log shows only arm64. | x64 only (no ARM64; Windows on ARM would run it under emulation) | arm64, device only (`-DCMAKE_OSX_ARCHITECTURES=arm64`, release.yml:118-119). No simulator slice. |
| Minimum OS | **Not set by the project** (CMAKE_OSX_DEPLOYMENT_TARGET is empty). The local build has `minos 27.0` = the host OS (otool on build/Deepwater.app), so the CI .dmg most likely has **minos 26.x**: it would not start on macOS 15 or earlier. Inferred, not checked on the asset (§4). dw-translate needs macOS 26 anyway. | Qt 6.12's floor: Windows 10 1809+ / 11, x64. deepwater-llm needs an AVX2 CPU. | Qt's iOS default, **iOS 18.0** (build-ios CMakeCache: `CMAKE_OSX_DEPLOYMENT_TARGET=18`, binary `minos 18.0`). iPhone and iPad (`TARGETED_DEVICE_FAMILY 1,2`). |
| Inside | Deepwater.app with Qt frameworks (macdeployqt), **deepwater-llm** (Metal, embedded shaders) and **dw-translate** in Contents/MacOS. Only the SQLite driver is kept. | Deepwater.exe, **deepwater-llm.exe** (CPU), Qt DLLs and plugins, qt.conf, VC++ runtime + UCRT (CMakeLists.txt:208-241). The smoke test checks these files (windows.yml:104-106). No dw-translate, no PDF or OCR engine. | Deepwater.app with Qt **static**, the QTBUG-151881 compositor patch (CMakeLists.txt:89-93), the asset catalogue icon. **No helpers** (no llama.cpp at all). About 21 MB. |
| Signing | **Ad hoc** (`codesign --sign -`, MacDist.cmake), not notarised. A downloaded .dmg meets Gatekeeper ("Open Anyway" in Privacy & Security); in-app updates avoid quarantine. | **Unsigned** NSIS installer and exe: SmartScreen warning. The update needs UAC. | **Unsigned** .ipa (CODE_SIGNING_ALLOWED=NO). It must be sideloaded (Sideloadly or AltStore); with a free Apple ID it expires after 7 days. |
| CI checks | Build, package, **smoke test** (Overview screenshot from the packed app) | Build, package, smoke test from the unpacked zip with Qt off the PATH, **silent install** check | **Build only**: no launch, no test (no arm64 simulator kit) |
| Unit tests in CI | none | none | none |
| Release v0.3.0 assets | Deepwater-0.3.0-macos.dmg 45.2 MB | -win64.exe 52.5 MB, -win64.zip 64.2 MB | -ios.ipa 20.9 MB |

Other build differences: hardening flags differ (libc++ FAST mode on clang, `_MSVC_STL_HARDENING` on MSVC, CMakeLists.txt:70-75), as do warning levels (/W4 versus -Wall -Wextra). On iOS, Qt links GuiPrivate for the patch and paths are rewritten with `-ffile-prefix-map`.

## 4. What I could not establish from the code

- **Windows runtime of the process features.** I found no evidence that a local model, Claude Code, `--mcp-stdio` or the Claude Code / Desktop registration has ever run on Windows. The smoke test only opens the Overview. Particular doubts: the GUI-subsystem exe used as an MCP stdio server (it should work through inherited pipe handles), `claude.cmd` versus `claude.exe` from npm, and deepwater-llm started with a POSIX PATH and no SystemRoot.
- **The exact minimum macOS of the released .dmg.** The mechanism is clear (no deployment target, so the runner's version is used). To confirm, run `otool -l` on the binary in Deepwater-0.3.0-macos.dmg and read LC_BUILD_VERSION minos. The same check would confirm arm64-only.
- **iOS behaviour on device.** The CI .ipa is never launched. From the notes: on 2026-11-21 the user's iPhone ran Global › Overview with live data, and later installs "failed because the phone was locked". Not verified on device: the GL views (my reading says they are blank), file dialogs and security-scoped files from Files, `openUrl` on local files and folders, memory with preload, keyboard behaviour, safe areas in every page, and behaviour after backgrounding (WebSockets and timers resuming).
- **iPad:** layouts at 768 px and wider use the desktop layouts; nothing was found that checks an iPad specifically.
- **QuickJS/Pine on the iOS main thread (1 MB stack):** withJsStack moves work to a 16 MB thread (JsStack.cpp:42-50). That should hold, but it has not been run on the device.
- **Numerical parity** of Charts and technical-data results between MSVC and clang. The bit-exact tests (qtm_test_core) run on macOS only.
