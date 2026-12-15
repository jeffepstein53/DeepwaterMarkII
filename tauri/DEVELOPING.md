# Deepwater — developer guide

How to build, run, test and release the Tauri app. How it is built and the rules the code follows:
[`../docs/ARCHITECTURE.md`](../docs/ARCHITECTURE.md). What a page must look like and do:
`../docs/reference/<Tab>/<sub>.md`. Commands below run from `tauri/` unless they say otherwise.

## Prerequisites

- Rust stable, Node 22 (≥ 22.15 for the interface unit tests), npm.
- CMake and a C++ compiler: `crates/dw-llm-helper` builds the `deepwater-llm` sidecar from `third_party/llama.cpp`
  (`DW_LLM_SKIP=1` skips it; AI › Agents then says the runner is missing).
- macOS: Xcode (swiftc builds the `dw-translate` sidecar; `DW_TRANSLATE_SKIP=1` skips it). CI uses the macOS 26 SDK.
- Windows: NASM (aws-lc, the TLS of the HTTP client).
- Linux: the packages of the Linux step in `../.github/workflows/tauri.yml` (WebKitGTK 4.1, libayatana-appindicator3,
  librsvg2, patchelf, libssl, libxdo …).
- Screenshots and icons: Playwright's WebKit (`npx playwright install webkit`).

```
npm install
```

## Run

```
npx tauri dev                       # the app; Vite on 127.0.0.1:1420 reloads the interface on change
npx tauri build                     # release bundles of this system: src-tauri/target/release/bundle
npx tauri build --debug --bundles app   # a debug .app (macOS), what tools/app-shot.sh looks for
```

Interface only, in a browser, against the dev bridge (the registry over HTTP, `crates/dw-dev`):

```
npm run bridge                      # cargo run -p dw-dev, port DW_BRIDGE_PORT (default 1421)
npm run dev                         # Vite, port DW_UI_PORT (default 1420)
# open http://127.0.0.1:1420/?page=positioning/cot   (?bridge=<port>, ?lang=fr, ?theme=glacier, ?DW_X=… hooks)
curl -s -XPOST 127.0.0.1:1421/rpc -d '{"method":"cot.report","args":{"market":"EUR"}}'   # one method alone
```

Run the bridge with `DW_PROFILE` set when you do not want it to use your own data folder.

### Dev flags of the app

Unknown flags are ignored. Use the test-only ones with `DW_PROFILE`.

| Flag | Does |
|---|---|
| `--page tab/sub` | Opens that page (saved as `ui.page`) |
| `--lang en\|fr`, `--theme <id>` | Language, theme (saved, like the Options dialog) |
| `--size WxH` | Window size; below 640x480 the minimum is lifted (phone layout) |
| `--options`, `--updates`, `--help-page chapter[#section]`, `--help-search text` | Opens that window at launch |
| `--goto tab/sub [--goto-at ms]` | Opens that page later (default 5000 ms), after the background preloads |
| `--quit-after ms` | Normal exit after that long (profiling) |
| `--selftest file.json` | The window's plumbing and this platform's engines (rpc, events, plugins, menu, pdf.js, OCR, translator, child killed at exit), report to the file, exit code 1 on a failed check (`ui/shell/selftest.ts`). Its `csp` check fails if the CSP (`tauri.conf.json`) is not applied or blocked anything, and its `fs` check if the page can write a file no dialog picked; the CSP only applies to built apps, not `tauri dev`. `DW_SELFTEST_DELAY=<ms>` lets a page load before the checks |
| `--layout-audit dir [--audit-sizes WxH,…] [--audit-pages a/b,…] [--audit-load ms]` | Every page alone at each size; `<dir>/report.txt` lists MIN, CUT, TEXT, HSCROLL (`ui/shell/audit.ts`) |
| `--perf-audit dir [--perf-load ms] [--perf-idle ms] [--audit-pages …]` | Every page in turn; `<dir>/perf.tsv` + `report.txt` (build, paint, CPU, memory) |
| `--complete-ml-references` | No window: adds the references to older ML runs, then quits |
| `--mcp-stdio` | No window: the MCP bridge Claude Code / Claude Desktop start |

The audits run with no services, no preloads and no instance lock.

### Environment variables

| Variable | Does |
|---|---|
| `DW_PROFILE=<dir>` | Settings and data under `<dir>` (`<dir>/settings.json`, `<dir>/data`). API keys `keys.*` are still read (never written) from your own settings |
| `DW_CACHE_DIR=<dir>` | HTTP and other caches there; share one between test runs to spare the sources |
| `RUST_LOG` | Log filter on stderr (default `info`) |
| `DW_STARTUP_OUT=<file>` | The launch timings as JSON once the first page is painted (the log always has the `[startup]` line) |
| `DW_NET_LOG=1` | One line per network request (host and path, queue wait, time on the wire, size) |
| `DW_CHARTS_API=0` | No Charts local API and no alert checker for this run; `PORT=<n>` picks the API's first port |
| `DW_CHARTS_OFFLINE=1` | Charts providers answer from `../quant-terminal/test/fixtures` (no network) |
| `DW_UPDATE_NTFY=off` | No update notification stream (CI smoke tests) |
| `DW_UI_PORT`, `DW_BRIDGE_PORT` | Vite and dev bridge ports (several worktrees at once) |
| `DW_LLM_SKIP=1`, `DW_TRANSLATE_SKIP=1` | Skip building the sidecars |
| `DW_*` page hooks | Read by pages with `hook('DW_X')`: env var for the app, `?DW_X=` in a browser (e.g. `DW_TZ`, `DW_NOW`) |

## Add things

- **A method:** in your crate's `register`, `r.method("<service>.<verb>", f)` with `async fn f(a: Args) ->
  anyhow::Result<R>` (serde, camelCase). Add a typed wrapper in `ui/api/<domain>.ts`. Heavy work in
  `tokio::task::spawn_blocking`.
- **A source:** `r.source(Source { id, publisher, hosts, access, pace_ms, data, terms, pages, .. })` before the first
  request, then `dw_core::net::fetch(net::Request::get(url).ttl(secs))`.
- **A page:** `registerPage('<tab>/<sub>', () => import('./<sub>/<Page>'))` in `ui/pages/<tab>/index.ts`, and the entry
  in `ui/shell/nav.ts` (label and description in English, translated with `t('nav', …)`).
- **An AI tool:** `r.tool(ToolDef::new(name, skill, description, schema, handler).clock(Clock::AsOf))` in your crate
  (`dw_core::tools`); the agents and the MCP server list it from there.
- **A background service:** `r.on_start(|| { tokio::spawn(…); })`; state to save at quit: `r.on_quit(…)`. A child
  process: `dw_core::procs::track(child.id())`, so it is killed at quit.
- **A crate:** `crates/dw-<name>` with `pub fn register(r: &mut dw_core::Registry)`, then one line in
  `crates/dw-registry/src/lib.rs`. Version, edition and licence from the workspace.

## Test

```
cd src-tauri
DW_PROFILE=$TMPDIR/dw-test-profile DW_CACHE_DIR=$TMPDIR/dw-test-cache cargo test --workspace   # ~540 tests
cargo test -p dw-charts                                   # one crate
cd .. && npx tsc --noEmit                                 # type check
node scripts/i18n-check.mjs                               # French missing? (exit code 1)
node --import ./src-tauri/crates/dw-charts/tests/ui/register.mjs --test 'src-tauri/crates/dw-charts/tests/ui/*.test.mjs'   # 21 interface unit tests (Charts, custom tab grid)
```

- A `cargo test` binary without `DW_PROFILE` runs in a temporary profile of its own. Never point `DW_PROFILE` at real
  data.
- Network in tests: `dw_core::net::testing::install(|req| FakeReply::json(…))` (dev-dependency feature `test-net`).
  Nothing leaves the machine while it is installed.
- Fixtures: `crates/<crate>/tests/fixtures/` (dw-charts: `fixtures/core`, `fixtures/data`; also dw-data and
  dw-positioning). The Node scripts that dumped quant-terminal's reference values are in `crates/dw-charts/tests/tools/`.
  The Pine reference test reads `../docs/charts/pine/`.
- Windows OCR has its own test: `cargo test -p dw-economy --test ocr` (CI runs it on Windows).
- CI (`../.github/workflows/tauri.yml`) runs all of this: the whole workspace on macOS, the domain crates on Windows and
  Linux, then builds each system's bundles and smoke-tests them (`--selftest` from the packed .dmg, the installed
  Windows app, the AppImage under xvfb).

## Screenshots

```
node tools/shot.mjs <tab/sub> out.png [delay ms=8000] [WxH=1600x1042] [--lang fr] [--theme glacier] [--hook K=V]…
                    [--hover x,y] [--click x,y[;x,y…]] [--grab-modal dialog.png] [--scale 2]
node tools/shot.mjs --stop                                 # stop the bridge and Vite it started (same ports)
node tools/sizes.mjs <tab/sub> <out dir> [delay] [WxH…]    # the size matrix, 1024x600 to 3440x1360
node tools/layout-audit.mjs <dir> [--audit-sizes …] [--audit-pages …]   # the layout audit with one capture per page and size
tools/app-shot.sh <tab/sub> out.png [delay] [WxH] [binary] # macOS: the real app's window (needs screen recording permission)
```

`shot.mjs` renders in WebKit (the macOS and iOS engine) against the dev bridge, in a test profile under `$TMPDIR`, and
starts the bridge (debug build of `dw-dev`) and Vite when they are not running. They stay up for the next shot: after
changing Rust, run `--stop` so the bridge is rebuilt. A page can save shots during scripted steps by logging
`[dw-shot] <file>`, and end the wait with `[dw-quit]`. 1600x1042 is the reference size (page area 1600x966).

`app-shot.sh` uses the bundle at `src-tauri/target/{release,debug}/bundle/macos/Deepwater.app`; `DW_LANG=fr` and
`DW_THEME=<id>` pass through.

## French texts

`i18n/fr.json` is the source of the French, `{ context: { English: French } }`, read by `ui/core/i18n.ts` and
`dw-core/src/i18n.rs`.

1. Write the English with `t('<context>', 'Text')` (TypeScript) or `tr("<context>", "Text")` (Rust).
2. `node scripts/i18n-check.mjs` lists the texts without French, with a proposal when the same English exists under
   another context (`--json` for a list).
3. Add the French to `i18n/fr-tauri.json` (same shape; it wins over fr.json).
4. `npm run i18n` (`node scripts/i18n.mjs`) merges it into `i18n/fr.json`.

Texts built at run time (a variable, a `${…}` template) cannot be checked. Plurals: `tn` / `trn` with `%n`.

## Icons

```
node tools/app-icons.mjs [mac] [win] [full] [android]      # no argument: all of them
```

From `src-tauri/icons/deepwater.svg`: `icon.icns` (macOS grid), `icon.ico` (10 sizes) and the PNGs, the iOS
`AppIcon-1024.png` in `gen/apple`, the Android adaptive launcher icon in `gen/android`.

## iOS

The Xcode project is committed in `src-tauri/gen/apple` (iPhone and iPad, iOS 18, bundle
`com.deepwater-terminal.Deepwater`). Needs Xcode, XcodeGen (`brew install xcodegen`) and the Rust iOS targets
(`rustup target add aarch64-apple-ios aarch64-apple-ios-sim`).

```
npx tauri ios dev                                          # simulator (or a device with a signing team)
npx tauri ios build --target aarch64 --ci --no-sign --archive-only   # what CI does (tauri-ios.yml)
```

CI packs the archive's `Deepwater.app` into an unsigned `Deepwater-<version>-ios.ipa` for Sideloadly or AltStore. No
sidecars on iOS: no local model runner; EN→FR translation is the in-app Swift library
(`crates/dw-translate-helper/swift/DWTranslateIOS.swift`); print and Quick Look come from `crates/dw-ios-platform`.

## Android

The Gradle project is committed in `src-tauri/gen/android` (package `com.deepwater_terminal.Deepwater`, minimum SDK
24). Needs Java 17 to 26, the Android SDK (platform 37, build tools 36) and NDK (CI: 28.2.13676358, `NDK_HOME` set),
and `rustup target add aarch64-linux-android`. `rquickjs-sys` makes its bindings with bindgen: set `LIBCLANG_PATH` to
the NDK's libclang folder and `BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android=--sysroot=<ndk>/toolchains/llvm/prebuilt/<host>/sysroot`.

```
npx tauri android dev                                      # emulator or a connected phone
npx tauri android build --apk --target aarch64 --ci        # what CI does (tauri-android.yml)
```

CI aligns and signs the APK: with the repository secrets `ANDROID_KEYSTORE_B64`, `ANDROID_KEYSTORE_PASSWORD`,
`ANDROID_KEY_ALIAS` (and `ANDROID_KEY_PASSWORD`) it uses that key, so a new version installs over the old one;
without them, a debug key made for the run (uninstall an older copy first). Android-only code: `DeepwaterPlugin.kt`
(print dialog, `content://` file names), reached through `platform.printPdf` and `platform.displayName`.

## Release

1. Set the same version in `package.json`, `src-tauri/tauri.conf.json` and `[workspace.package]` of
   `src-tauri/Cargo.toml`. CI's version gate fails when they differ or when the tag does not match.
2. Commit, then tag with the release notes as the tag message (Markdown) and push the tag:

   ```
   git tag -a v2.6.0 -m "<what's new>"
   git push origin v2.6.0
   ```

3. `tauri.yml` builds and tests every platform, smoke-tests the desktop bundles, then publishes release `vX.Y.Z`
   (`gh release create --notes-from-tag`) with `Deepwater-X.Y.Z-macos.dmg`, `-win64-setup.exe`, `-win64.zip`,
   `-linux.AppImage`, `-ios.ipa`, `-android.apk`, any `.app.tar.gz` or `.deb` the build made, and one
   `SHA256SUMS.txt` over them all. Then it posts the tag to the ntfy topic the running apps listen to.

Pushes and pull requests to `main` and manual runs build and test without publishing. In 2.5.0 the updater is off: no
repository is set in `crates/dw-app/src/updater.rs` and `NTFY_TOPIC` is empty in `tauri.yml`, so nothing is announced
and no app checks for updates. Set both to turn it on.
