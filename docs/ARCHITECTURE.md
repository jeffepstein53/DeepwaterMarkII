# Deepwater — architecture and conventions

Deepwater is a Tauri 2 app: a Rust back end and a React 19 + TypeScript interface (Vite) in the system webview
(WKWebView on macOS and iOS, WebView2 on Windows, WebKitGTK 4.1 on Linux, Android WebView). Everything is in
`tauri/`. How to build, run and test it: [`../tauri/DEVELOPING.md`](../tauri/DEVELOPING.md).

## Layout

```
tauri/
  src-tauri/                 Rust workspace (one version for every crate: [workspace.package] in Cargo.toml)
    src/main.rs              --mcp-stdio and --complete-ml-references run without a window; else lib.rs
    src/lib.rs               the window, the ONE command `rpc`, events forwarded as `dw-event`, dev flags, macOS menu,
                             notification clicks, the instance lock, the Android plugin
    crates/dw-core           paths, settings, rpc registry, events, sources registry + health, net (HTTP), tools, i18n,
                             procs (child processes, quit hooks), the import of the Qt app's preferences
    crates/dw-market         instrument catalogue (127 markets), QuoteHub (Yahoo spark quotes), candles
    crates/dw-global         sessions, FX strength
    crates/dw-news           wire and its archive, calendar and actuals, news feed, EN→FR translation, Squawk TV page
    crates/dw-economy        macro store, central banks and implied odds, yield curves, fundamental scores, OCR
    crates/dw-geo            Geo tab: live AIS ships (AISStream.io websocket, on demand)
    crates/dw-positioning    retail sentiment (Myfxbook), COT, bank forecasts, risk sentiment
    crates/dw-market-tab     Market tab analytics (seasonality, technical heatmap, liquidity)
    crates/dw-charts         Charts tab: indicators, backtests, quant checks, custom JS, Pine, local API, alerts
    crates/dw-account        journal, statement importers, live bridge, contract specs
    crates/dw-data           Data tab: macro-data and technical-data databases, collectors
    crates/dw-ml             ML data sets, trainer, runs, comparisons
    crates/dw-ai             local models, AI › Agents environments, Claude Code, MCP server and bridge
    crates/dw-sources        Sources tab
    crates/dw-app            data watchdog, alerts, daily backup, updater, background refresh
    crates/dw-registry       calls every crate's register(); only this crate knows the full list
    crates/dw-dev            dev bridge: the registry over HTTP for a browser (POST /rpc, GET /events)
    crates/dw-llm-helper     builds the deepwater-llm sidecar (llama.cpp) for the desktop systems
    crates/dw-translate-helper  builds the dw-translate sidecar (macOS) / the in-app translator (iOS)
    crates/dw-ios-platform   iOS print sheet and Quick Look
    gen/apple, gen/android   the iOS (Xcode) and Android (Gradle) projects, committed
    binaries/                sidecars copied there by the helpers' build scripts (git-ignored)
    tauri.conf.json (+ .macos / .windows / .ios / .android)   bundle settings per platform
  ui/
    main.tsx, App.tsx        loads settings and hooks, then the shell
    core/                    ipc (call / on), page hooks, settings, i18n (t), theme (pal / map / font), format,
                             quotes, canvas, touch
    kit/                     Panel, PillBar, LiveBadge, StatusOverlay, Tip / TipBox, Flag
    shell/                   Header, PageHost (keep-alive, preloads), nav table, page registry, options, help, updates,
                             notifications, self-test, audits
    pages/<tab>/index.ts     registerPage('<tab>/<sub>', () => import('./<sub>/<Page>'))
    api/<domain>.ts          typed wrappers of a domain's RPC methods
  public/                    fonts, flags, icons, help chapters (help/<en|fr>/<id>.md), ML trainer, page assets;
                             each asset folder has a SOURCES.txt
  i18n/fr.json               French texts, shared by the interface and Rust (fr-tauri.json: new ones, merged in)
  tools/, scripts/           screenshots, audits, icons, i18n
  third_party/               llama.cpp (MIT), PineTS 0.13.1 (AGPL-3.0)
  helpers/llm/main.cpp       the deepwater-llm runner
```

Pages: Global (3), News (4), Economy (2), Geo (1), Positioning (4), Market (5), Charts (1), Account (2), Data (2), AI (3),
Sources (2): 29 in `ui/shell/nav.ts`. Page ids are `<tab>/<sub>`, e.g. `positioning/cot`.

## How the interface talks to Rust

One Tauri command, `rpc {method, args, bg?}`. Each domain crate registers its methods, sources, AI tools and start /
quit hooks in its own `register` function; `dw-registry` calls them all at startup. No crate adds a Tauri command.

```rust
pub fn register(r: &mut dw_core::Registry) {
    r.source(Source { id: "cftc".into(), publisher: "CFTC Socrata".into(), hosts: vec!["publicreporting.cftc.gov".into()],
        pace_ms: 1000, data: "COT reports".into(), terms: "Public domain (US gov)".into(),
        pages: vec!["positioning/cot".into()], ..Default::default() });
    r.method("cot.report", cot_report);           // async fn cot_report(a: CotArgs) -> anyhow::Result<CotReport>
    r.tool(ToolDef::new(/* name, skill, description, JSON schema, handler */));
    r.on_start(|| { tokio::spawn(archive_loop()); });   // services that run from launch
    r.on_quit(|| { /* quick, synchronous: mark state, write a file */ });
}
```

TypeScript: `await call<CotReport>('cot.report', { market: 'EUR' })`, or in a component
`useRpc<CotReport>('cot.report', { market }, [market], 60_000)` (the refresh stops while the page is hidden).

- Method names: `<service>.<verb>` (`wire.items`, `calendar.week`, `cot.report`). Arguments: one JSON object, camelCase
  (`#[serde(rename_all = "camelCase")]`); a missing argument object reads as `{}`. Results: serde structs, camelCase.
  Errors reach the interface as text. About 380 methods are registered; `rpc.methods` lists them.
- Events: `dw_core::events::emit("wire", item)` → `useEvent('wire', cb)` or `on('wire', cb)`. The app forwards them as
  the window event `dw-event` {topic, payload}; the dev bridge as server-sent events. Topics: the domain name
  (`quotes`, `wire`, `ml`, `settings`) or `<domain>.<what>` (`charts.alertFired`, `calendar.actual`, `app.notify`,
  `app.menu`, `app.notification.clicked`).
- Preloads: the shell builds the heavy pages hidden, one by one, a few seconds after launch. Their calls carry `bg`
  (the page id), so their requests wait behind the visible page's; opening the page promotes them (`net.promote`).
  A page's code is loaded before the shell switches to it (a press on its tab starts it), so it mounts in one go: a
  lazy page would suspend, and React 19 holds the reveal of a Suspense boundary for up to 300 ms.
- Outside Tauri (Vite in a browser, screenshots), `ui/core/ipc.ts` talks to the dev bridge
  (`crates/dw-dev`, `http://127.0.0.1:1421`, loopback only) with the same methods and events.

## Processes and local servers

- The app: one process (Rust + webview). One Deepwater per data folder: `<data>/instance.lock`; a second one says so
  and quits (desktop only; the audits skip the lock).
- Child processes, each tracked with `dw_core::procs::track` and killed at quit: `deepwater-llm` (one per lit AI ›
  Agents cube; under `sandbox-exec` on macOS, unsandboxed elsewhere and the chat says so), the ML trainer (macOS
  only, sandboxed) and pip, `claude`, `dw-translate` (macOS). Phones start no other program.
- `Deepwater --mcp-stdio`: a second, windowless process that Claude Code or Claude Desktop starts. It relays tool calls
  to the open app's MCP server (127.0.0.1, port and key in `<data>/mcp/connection.json`, removed at quit). Off by
  default (AI › LLM › Integration).
- The Charts local API on `127.0.0.1:3777` (or the next free port, up to 20 more), every request with the key of
  `<data>/charts/api-token` (mode 0600) as `Authorization: Bearer`: see [`charts/api.md`](charts/api.md).
- The Squawk TV player page on `127.0.0.1:<port the system picks>/squawk-tv` (YouTube refuses an embed whose page is
  not http(s); `dw-news/src/tvpage.rs`). Not on Android.

## Data folder

`dw_core::paths::data("<domain>")` (durable) and `paths::cache("<what>")` (re-downloadable, default `<data>/cache`).
The folder is the Qt app's, so a user's journal, alerts, archives and databases carry over:

| System | Folder |
|---|---|
| macOS | `~/Library/Application Support/deepwater-terminal/Deepwater` |
| Windows | `%APPDATA%\deepwater-terminal\Deepwater` |
| Linux | `~/.local/share/deepwater-terminal/Deepwater` |
| iOS | `<app container>/Library/Application Support/deepwater-terminal/Deepwater` |
| Android | `/data/data/com.deepwater_terminal.Deepwater/files` |

- `settings.json`: every preference, one JSON object, keys with dots. On first run the Qt preferences are imported
  once (macOS plist, Windows registry, Linux INI: `dw-core/src/qt_prefs.rs`).
- Subfolders by domain: `wire/`, `news/`, `macro/`, `macro-data/`, `technical-data/`, `charts/`, `account/`, `banks/`,
  `positioning/`, `sources/` (`health.json`), `ml/`, `models/`, `ai/env-N/`, `mcp/`, `trials/`; HTTP cache in
  `cache/http/`.
- `DW_PROFILE=<dir>` (tests) moves the data to `<dir>/data` and the settings to `<dir>/settings.json`.
  `DW_CACHE_DIR=<dir>` moves the cache only.
- Daily backup (desktop only): `~/DEEPWATER MARK II - Saves/<yyyy-MM-dd>/`, 14 days kept (`dw-app/src/backup.rs`).

## Rules

- **Real data only.** No invented numbers. A value with no free source shows "—" with a tooltip saying why. Values
  the app computes itself (scores, gauges, AUTOMATED READ texts) say so ("computed by Deepwater from …").
- **Sources first.** A new outside source is declared with `r.source(Source { … })` (hosts, pace, access, data, terms,
  pages) before any request. Respect terms and robots.txt. Never bypass a block (403, Cloudflare challenge, captcha),
  never rotate user agents. A source feeding a new page lists that page in `pages`: Sources › Sources graph is drawn
  from these lists only.
- **One HTTP client.** Every request goes through `dw_core::net::fetch` (per-host pacing, disk cache with TTL, stale
  fallback, health, the Sources tab's switches). No other `reqwest` client.
- **Never block.** Heavy parsing or computing: `tokio::task::spawn_blocking`. Never block the async runtime or the
  interface thread. Long-lived state: `static X: OnceLock<Mutex<…>>` inside the crate.
- **Files.** Durable data under `paths::data`, re-downloadable data under `paths::cache`. Keep the existing file names
  and formats: users' data comes from the Qt app and from earlier versions. Write with `paths::write_atomic`. A folder
  a sandboxed child can write is checked with `paths::inside_no_link` before the app follows a path in it. SQLite:
  `rusqlite` with `bundled`.
- **Settings.** Keys with dots, `<tab>.<page>.<name>` (the Qt app's keys, so preferences carry over). Rust:
  `dw_core::settings::{string, bool, f64, string_list, set_value}`. Interface: `get` / `set` from `ui/core/settings.ts`.
  API keys: `settings::api_key("fred")` (stored as `keys.fred`). The interface cannot read `keys.*` or `secret.*`; it
  sets them with `sources.setKey`. Never log, return, print or screenshot a key. Passwords (Myfxbook) are never stored.
- **Colours and fonts from the theme.** CSS `var(--panel)`, `var(--accent)` …; canvas `pal().x`, and `map('#hex')` for a
  colour designed for Deepwater (it takes the same role in the other themes). Fonts: JetBrains Mono, Inter, Chakra
  Petch, Rajdhani (`font.mono(12, 700)` on a canvas). No literal colours in pages except chart series palettes. The light
  themes (Glacier, Dune, Sakura) must work on canvases: repaint on `useThemeRevision()` (`useCanvas` does it).
- **Texts.** Every visible string goes through `t('<context>', 'English', ...args)` in TypeScript and
  `dw_core::i18n::tr` / `trf` / `trn` in Rust. The contexts are the Qt app's (`news`, `charts`, `nav` …), so French
  already exists for identical English. `node scripts/i18n-check.mjs` must pass (CI runs it).
- **Hidden pages do nothing.** A page is built on its first visit and stays mounted, hidden. Timers, polls and
  animations use `useInterval`, `useAnimationFrame`, `useQuotes`, `useRpc(…, refreshMs)`, which stop while the page is
  hidden, and while the window is out of sight (minimised, covered, the app in the background on a phone:
  `useAppVisible()`; Rust hears it as `app.visibility`, `dw_core::lifecycle`). No timer of your own without
  `usePageActive()`. Animations ≤ 30 fps.
- **Painted widgets** are `<canvas>` with `useCanvas`. A finger drag on a canvas sends no mouse moves in a webview: use
  `fingerMouse` / `fingerScroll` from `ui/core/touch.ts`. Tooltips: `Tip` / `TipBox`. Links from outside data:
  `openWebLink(url)`.
- **Sizes.** The reference size is a 1600x1042 window (page area 1600x966). Pages must work from 1024x600 to 3440x1360
  (the window's own minimum is 640x480) and have a phone layout when the reference page has one. The header turns
  compact (☰ drawer) on a phone.
- **AI tools.** Data reaches a model only through a skill's tool (`r.tool(ToolDef …)`), never pasted into a prompt. Each
  tool declares its clock: `Live` tools are refused in evaluation mode, `AsOf` tools answer as of `caller.as_of`,
  `Timeless` tools hold no market data. A new tool is `Live` until it honours the clock.
- **Page hooks.** Test hooks are `DW_*` names read with `hook('DW_X')`: a URL parameter `?DW_X=…` (browser) or an env
  var (the app passes them through `app.env`). Keep the ones tests use.
- **Tests never touch the user's data.** Run them with `DW_PROFILE` (the tools do it). A `cargo test` binary without
  `DW_PROFILE` gets a temporary profile of its own (`paths::profile_dir`); never remove that guard.

## Traps

- **Files compiled in from outside `src-tauri`.** `i18n/fr.json`, `third_party/pinets/pinets.js`, `public/ml/train.py`
  and its lock files, `docs/charts/indicator-template.js` and `docs/charts/alert-example.js` are `include_str!`-ed;
  `LICENSE` and `docs/charts/NOTICE.md` are bundled (`tauri.conf.json` resources). Moving one breaks the build. Tests
  also read `docs/charts/pine/*.pine` and `quant-terminal/test/fixtures/`.
- **A method or tool name registered twice panics at startup.** So does a second `rpc::install`.
- **`f64` NaN** turns into `null` in JSON: use `Option<f64>`, so the type says a value can be missing.
- **The dev bridge is a built binary.** After changing Rust, `node tools/shot.mjs --stop` (same ports), then the next
  shot rebuilds and restarts it.
- **The fake network** (`dw_core::net::testing`, feature `test-net`) is for `[dev-dependencies]` only; a release build
  with it fails on purpose (`compile_error!`).
- **Yahoo spark:** at most 20 symbols per request. At the weekend only crypto moves.
- **Dev flags:** unknown flags are ignored, so a typo fails silently. Page hooks are env vars `DW_*`, not flags.
- **Windows:** Tauri's file-drop handler is turned off (it stopped the pages' HTML5 drag and drop: AI › Agents). Do not
  turn it back on.
- **Phones:** no sidecars (`tauri.ios.conf.json` and `tauri.android.conf.json` empty `externalBin`), no child
  processes. Code that starts one must check the platform. `rquickjs-sys` needs `bindgen` and libclang for iOS and
  Android (`dw-charts/Cargo.toml`).
- **Webview engines differ.** Build target is Safari 16 (`vite.config.ts`). Screenshots use WebKit (`tools/shot.mjs`),
  the engine of macOS and iOS; check Windows (WebView2) and Linux (WebKitGTK) through CI's smoke tests at least.
- **Interface unit tests need Node ≥ 22.15** (`module.registerHooks`), and Node 22 runs no folder: pass a glob.
- **Never wait with `until ! pgrep -f "<words>"`:** the waiting shell's own command line contains the words, so the
  loop matches itself and never ends (three such shells ran for 40 min on 2026-11-14). Wait on the PID you started
  (`wait $pid`) or run the command in the foreground.
