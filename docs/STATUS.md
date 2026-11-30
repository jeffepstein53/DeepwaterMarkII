# Deepwater — status (2026-11-29)

Version 2.5.0, the Tauri 2 app in `tauri/`. The 28 pages of the Qt app are ported with the same sources,
computations, settings keys, data folder and file formats. The Qt code was removed from the tree (it is in the git
history). Details of how it is built: [`ARCHITECTURE.md`](ARCHITECTURE.md); how to work on it:
[`../tauri/DEVELOPING.md`](../tauri/DEVELOPING.md).

## By platform

| | macOS | Windows | Linux | iOS | Android |
|---|---|---|---|---|---|
| Package (CI) | `.dmg`, Apple silicon, macOS 11+ | NSIS installer + portable `.zip`, x86-64 | AppImage + `.deb`, x86-64 | unsigned `.ipa`, iOS 18+ | `.apk`, arm64, API 24+ |
| Packed app started by CI (`--selftest`) | yes, from the `.dmg` | yes, after a silent install | yes, under xvfb | no (built only) | no (built only) |
| Picture OCR (Rates: RBA / RBNZ) | Apple Vision | Windows OCR | no | Apple Vision | no |
| EN→FR headline translation | macOS 15+ (`dw-translate` sidecar) | no | no | in the app, iOS 26+ | no |
| Local models (AI › Agents) | yes, sandboxed | yes, not sandboxed | yes, not sandboxed | no runner | no runner |
| ML training (AI › ML) | yes | no | no | no | no |
| Claude Code, MCP bridge (`--mcp-stdio`) | yes | yes (and `plugin/`) | yes | no | no |
| Daily backup | yes | yes | yes | no | no |
| Notifications | plugin | notification-area icon and balloon | plugin | plugin | plugin |

Everywhere: the updater is off in 2.5.0 (no repository and no ntfy topic are set), as it was in the Qt 2.5.0. On the
phones it would only open the release page.

## Verified by CI on 2026-11-29

Run 46312468252 of `.github/workflows/tauri.yml` (push to branch `tauri`, commit 364a25e): every job green.

- Version gate: `package.json`, `tauri.conf.json` and the Cargo workspace agree (2.5.0).
- macOS, Windows, Linux: type check, French texts complete (`scripts/i18n-check.mjs`), Rust tests (the whole
  workspace on macOS, about 540 tests; the domain crates on Windows and Linux), the 12 interface unit tests, release
  build, smoke test of the packed app with `--selftest` (rpc and events, plugins, menu, pdf.js, OCR, child processes
  killed at exit).
- Windows: the OCR test reads its test picture.
- iOS: the unsigned `.ipa` builds. Android: the `.apk` builds and is signed.
- The `Publish` job was skipped (it runs only on a `v*` tag). No release has been published yet.

During the port the iOS app was walked through in the iOS Simulator and the Android app in an emulator.

## Not verified yet

- On a real iPhone or iPad.
- On a real Android phone.
- On a real Windows machine (only CI's Windows runner has run it).
- A click on a system notification on macOS and Windows (it should bring the window forward and open the page).
- The update path end to end (it is switched off).
- A release from a `v*` tag (publish job, `SHA256SUMS.txt`, ntfy).

## Open points that do not depend on code

- Positioning › Retail Sentiment and the Markets Watch retail card need the user's Myfxbook account.
- Bank Research: only ING allows reuse; other banks would need a licence or written consent.
- Investing.com, FinancialJuice and Nasdaq feeds are off by default (Investing.com's robots.txt answers 403 to the app).

## History

- 2026-11-14: the Qt app had all sub-tabs built from the reference videos (specs in `reference/`), checked at
  1600x1042, then audited frame by frame against the videos (`audit/`: 362 findings, about 240 fixed, the rest matched
  or were documented deviations), made responsive from 1024x600 to 3440x1360.
- 2026-11-15: Sources tab (registry, health, switches, sources graph), AI tab (local models, agents), Facts tab (later
  renamed Data: Macro data, Technical data).
- 2026-11-16: Charts tab ported from Quant Terminal (`charts/PORT.md`); bug and performance audits.
- 2026-11-18: Pine Script through PineTS; Deepwater distributed under the AGPL-3.0 (the user's choice).
- 2026-11-18 to 11-22: technical data collection (Binance, Dukascopy forex, footprint archives), ML comparisons, platform
  parity audit (`audit/parity-2026-11-22/`).
- 2026-11-28/29: port to Tauri 2 decided by the user (Rust back end, one crate per domain; React + TypeScript), done in
  three waves of parallel agents, then a parity audit, iOS and Android apps and the release pipeline. CI green on all
  five platforms on 2026-11-29, then the Qt tree was removed.

The Qt app's detailed status, page by page and feature by feature, is this file's earlier versions in the git history.
