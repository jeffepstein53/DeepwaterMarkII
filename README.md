# Deepwater

Deepwater is a market terminal for macOS, Windows, Linux, iOS and Android. It shows markets, news, the economic
calendar, macro data, positioning, charts, a trading journal and local AI tools, all on real data from public sources.
When a value has no free source, the app shows "—" and says why.

It is a Tauri 2 app: a Rust back end (one crate per domain) and a React + TypeScript interface in a system webview.
The code is in [`tauri/`](tauri/). Version 2.5.0. Licence: GNU AGPL 3.0 ([`LICENSE`](LICENSE)).

## Tabs

| Tab | Pages |
|---|---|
| Global | Overview, Session Recap, Market Hours |
| News | Calendar, News Feed, Bank Research, Squawk |
| Economy | Macro, Rates |
| Positioning | Retail Sentiment, COT, Bank Positioning, Risk Sentiment |
| Market | Markets Watch, Seasonality, Fundamental Heatmap, Technical Heatmap, Liquidity |
| Charts | Charts (from [Quant Terminal](quant-terminal/), MIT: see [`docs/charts/NOTICE.md`](docs/charts/NOTICE.md)) |
| Account | Track Record, Risk Calculator |
| Data | Macro data, Technical data |
| AI | LLM, Agents, ML |
| Sources | Data Sources, Sources graph |

The in-app documentation (header **?**, or F1) explains each page. Its chapters are in `tauri/public/help/<en|fr>/`.

## Download

Releases are published on GitHub for each `v*` tag, with one `SHA256SUMS.txt` over the files:

| File | System |
|---|---|
| `Deepwater-X.Y.Z-macos.dmg` | macOS 11 or later, Apple silicon |
| `Deepwater-X.Y.Z-win64-setup.exe` | Windows x86-64 (installs in `Program Files\Deepwater`) |
| `Deepwater-X.Y.Z-win64.zip` | Windows x86-64, portable copy |
| `Deepwater-X.Y.Z-linux.AppImage` (and a `.deb`) | Linux x86-64 |
| `Deepwater-X.Y.Z-ios.ipa` | iOS 18 or later, unsigned (sign it with Sideloadly or AltStore) |
| `Deepwater-X.Y.Z-android.apk` | Android 7 (API 24) or later, arm64 |

## Build and run

```
cd tauri
npm install
npx tauri dev            # the app, with the interface reloaded on change
npx tauri build          # the installers of this system, in src-tauri/target/release/bundle
```

You need Rust (stable), Node 22, CMake and a C++ compiler (the local model runner is built from
`tauri/third_party/llama.cpp`). macOS also needs Xcode; Linux needs WebKitGTK 4.1 (the package list is in
`.github/workflows/tauri.yml`). iOS and Android builds, tests, screenshots and releases are in
[`tauri/DEVELOPING.md`](tauri/DEVELOPING.md).

## Repository

| Folder | What it holds |
|---|---|
| `tauri/` | The app: `src-tauri/` (Rust workspace, iOS and Android projects in `gen/`), `ui/` (interface), `i18n/`, `public/`, `tools/`, `scripts/`, `third_party/` (llama.cpp, PineTS), `helpers/llm/` |
| `docs/` | Architecture, status, page specifications, Charts API ([index](docs/README.md)) |
| `plugin/` | The Claude Code / Claude Desktop plug-in (Windows), which starts `Deepwater --mcp-stdio` |
| `quant-terminal/` | The original web app the Charts tab was ported from |
| `tools/` | Python checks for the data and the AI evaluation clock |
| `.github/workflows/` | `tauri.yml` (desktop builds, tests, release), `tauri-ios.yml`, `tauri-android.yml` |

Until November 2026 Deepwater was a Qt 6 / C++ app. That code was removed from the tree; it is in the git history.
Users of the Qt version keep their data: the Tauri app uses the same data folder and file formats, and imports the
Qt preferences on first launch.
