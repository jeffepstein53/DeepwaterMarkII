# Deepwater on Tauri 2 — porting brief

Deepwater moves from Qt 6 / C++ (repository root: `src/`, `CMakeLists.txt`) to **Tauri 2** (this folder, `tauri/`).
Tauri replaces Qt on every platform (macOS, Windows, Linux, iOS, Android) once it reaches parity; the Qt code stays
in the repository as the reference until then. Port **from the current Qt code**: same features, same sources, same
computations, same look. Read `../docs/ARCHITECTURE.md` (rules and traps of the Qt app: they still apply) and the specs
of your pages in `../docs/reference/<Tab>/<sub>.md`.

## Layout

```
tauri/
  src-tauri/                  Rust workspace
    src/lib.rs                the Tauri app: ONE command `rpc`, events forwarded as `dw-event` (do not edit)
    crates/dw-core/           paths, settings, rpc registry, events, sources registry + health, net (HTTP), i18n
    crates/dw-market/         instruments (127), QuoteHub (quotes), candles (Yahoo)       — shared, read-only for you
    crates/dw-<domain>/       one crate per domain: global news economy positioning market-tab charts account data ai sources app
    crates/dw-registry/       calls every crate's register() (do not edit)
    crates/dw-dev/            dev bridge: the registry over HTTP for a browser (do not edit)
  ui/                         React 19 + TypeScript (Vite)
    core/                     ipc (call/on), settings, i18n (t), theme (pal/map/font), format, page hooks, quotes, canvas
    kit/                      Panel, PillBar, LiveBadge, StatusOverlay, Tip/TipBox, Flag
    shell/                    header, page host (keep-alive), nav table, registry, options dialog, shellHooks
    pages/<tab>/index.ts      registerPage('<tab>/<sub>', () => import('./<sub>/<Page>'))
    api/<domain>.ts           typed wrappers of a domain's RPC methods (written by the domain's service owner)
  public/                     fonts, flags, icon (+ public/<domain>/ for your assets, with a SOURCES.txt)
  i18n/fr.json                French texts (from ../translations/*.ts by scripts/i18n.mjs), shared by UI and Rust
  tools/shot.mjs              WebKit screenshot of a page against the dev bridge
```

## How a page talks to Rust

Rust (your crate's `register`):
```rust
pub fn register(r: &mut dw_core::Registry) {
    r.source(Source { id: "cftc".into(), publisher: "CFTC Socrata".into(), hosts: vec!["publicreporting.cftc.gov".into()],
        pace_ms: 1000, data: "COT reports".into(), terms: "Public domain (US gov)".into(),
        pages: vec!["positioning/cot".into()], ..Default::default() });
    r.method("cot.report", cot_report);            // async fn cot_report(a: CotArgs) -> anyhow::Result<CotReport>
    r.on_start(|| { tokio::spawn(archive_loop()); });   // services that run from launch (wire archive, recorders)
}
```
TypeScript: `const rep = await call<CotReport>('cot.report', { market: 'EUR' })`, or in a component
`const { data, error, loading } = useRpc<CotReport>('cot.report', { market }, [market], 60_000)`.
Pushes: `dw_core::events::emit("wire", item)` → `useEvent('wire', cb)` / `on('wire', cb)`.

- Method names: `<service>.<verb>` (`wire.items`, `calendar.week`, `cot.report`). Arguments: one JSON object
  (camelCase, `#[serde(rename_all = "camelCase")]`); results: serde structs (camelCase). `f64` NaN → use `Option<f64>`.
- Heavy parsing/computation: `tokio::task::spawn_blocking`. Never block the async runtime.
- Long-lived state: `static X: OnceLock<Mutex<…>>` inside your crate (as the Qt singletons). Persistence under
  `dw_core::paths::data("<domain>")` (durable; **same folder and file formats as the Qt app**, so a user's journal,
  archives and databases carry over) or `paths::cache(...)` (re-downloadable). SQLite: `rusqlite` with `bundled`.
- Every outside request through `dw_core::net::fetch` (pacing, cache, stale fallback, health, switches). Declare the
  source first (`r.source`) with its terms; respect robots/terms; never bypass a block (403, challenge, captcha).
- Settings: `dw_core::settings::{string,bool,f64,string_list,set_value}`; keys with dots, **the Qt app's keys**
  (`<tab>.<page>.<name>`), so preferences carry over. API keys: `settings::api_key("fred")`; never log or return a key.
- Tools for the AI models (the Qt app's ai::ToolDef): any domain declares them in its own crate with
  `r.tool(ToolDef::new("ml_runs", "ml", "description for the model", json!({schema}), |args, caller| async { … })
  .clock(Clock::AsOf))` (dw_core::tools); the AI engine and the MCP server list and run them from there.
- Texts produced in Rust (AUTOMATED READ, verdicts…): `dw_core::i18n::tr("<qt context>", "English")` / `trf(…, &[args])`.

## Interface rules

- Look: the Qt page is the reference, pixel for pixel at 1600x1042 (page area 1600x966). Fonts JetBrains Mono / Inter /
  Chakra Petch / Rajdhani, sizes in px as in the Qt code (`theme::mono(12, Bold, 1.7)` → `font: 700 12px var(--mono);
  letter-spacing: 1.7px`).
- Colours only from the theme: CSS `var(--panel)` etc., canvas `pal().x` and `map('#hex')` for the Deepwater-designed
  colours the Qt code passes through `theme::map`. Light themes (Glacier, Dune, Sakura) must work on canvases too:
  repaint on `useThemeRevision()` (useCanvas does).
- Texts: every visible string through `t('<qt context>', 'English text', ...args)` — the Qt context of the string is in
  `i18n/fr.json` (the `.ts` files' `<name>`), so French comes for free when the English text is identical to the Qt one.
- Painted widgets (`paintEvent`) → `<canvas>` with `useCanvas`; widgets/layouts → DOM + CSS. Tooltips: `Tip` / `TipBox`
  (plain text). Links from outside data: `openWebLink(url)`.
- Pages stay mounted when hidden: use `useInterval`, `useAnimationFrame`, `useQuotes`, `useRpc(…, refreshMs)` — they stop
  while the page is hidden. No timer of your own without `usePageActive()`. Animations ≤ 30 fps.
- Responsive as the Qt page: 1024x600 to 3440x1360 (check 1280x800 and 2200x1300), phone layout where the Qt page has one
  (`ui::compact`: width < 700).
- Qt `DW_*` page hooks → `hook('DW_X')` (URL `?DW_X=…` or env var); keep the ones useful for tests.

## Ownership (several agents work at the same time, each in its own git worktree)

You own only the directories listed in your task. Do not edit shared files (`dw-core`, `dw-market`, `dw-registry`,
`dw-dev`, `src-tauri/src`, `src-tauri/Cargo.toml`, `ui/core`, `ui/kit`, `ui/shell`, `ui/main.tsx`, `ui/App.tsx`,
`package.json`, other domains' folders). Crate dependencies: add them to **your crate's** `Cargo.toml` (versions inline,
not `workspace = true` for new ones). A domain you need that another agent owns: call its RPC from the UI, or depend on
its crate's public Rust API **only if it already exists on your branch**. If you need a change in a shared file, make it
in your worktree so you can work, and list it precisely (file, diff, why) in your report; the lead applies it.
npm packages: none without listing them in your report (and why).

## Build and test

```
cd tauri && npm install                                  # once per worktree
cd src-tauri && cargo build -p dw-dev && cargo test -p dw-<yours>
cd .. && npx tsc --noEmit
DW_UI_PORT=<p> DW_BRIDGE_PORT=<p+1> node tools/shot.mjs <tab/sub> <out.png> 9000 1600x1042 [--lang fr] [--theme glacier]
node tools/shot.mjs --stop                               # (same ports) after changing Rust: the bridge is a built binary
curl -s -XPOST 127.0.0.1:<bridge>/rpc -d '{"method":"cot.report","args":{"market":"EUR"}}'   # a method alone
```
Use the ports of your task (several worktrees run at once). Tests run in a test profile (`DW_PROFILE`, defaults under
$TMPDIR): never point it at the user's data. Share the HTTP cache `DW_CACHE_DIR=<scratchpad>/http-cache` (given in your
task) to spare the sources.

Qt reference screenshots (built Qt app, given in your task as <qt build>):
`DW_PROFILE=<tmp>/qt-profile DW_CACHE_DIR=<shared cache> ../tools/shot.sh <tab/sub> out.png 9000 1600x1042 <qt build>`
Compare both side by side and iterate until they match (layout, fonts, colours, spacing, labels, hover states).

`cargo test` binaries without `DW_PROFILE` run in a temporary profile automatically (dw-core paths); never
remove that guard.

Port the Qt unit tests of your domain (`../tests/<domain>`) to `cargo test` where they test computations.

## Done means

Every feature of your Qt code exists, on real data, verified by screenshots (pages) or by `curl` / `cargo test`
(services); `cargo build -p dw-dev` and `npx tsc --noEmit` pass; work committed on your worktree branch
(`git add -A && git commit`, message `tauri: <domain> …`). Final report (≤ 60 lines): files, RPC methods (name → args →
result), shared-file changes needed (exact), sources (host, terms, pace), what matches the Qt app and what does not
(and why), screenshot paths, open points.
