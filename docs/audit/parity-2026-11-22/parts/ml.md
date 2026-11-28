# AI › ML — Qt (main) vs Cross (branch Cross)

Qt: `src/pages/ai/MlPage.cpp` (2901 l.), `src/pages/ai/MlCompareView.cpp`, `src/ml/{Catalog,Datasets,Environment,Runs,Compare,Comparison}.cpp`, `src/trials/Registry`, `resources/ml/{train.py,requirements-*.lock}`.
Cross: `cross/src/pages/ai/ml/{MlPage,Results,Compare,charts}.tsx, ml.ts`, `cross/src-tauri/src/services/ml.rs` + `ml/{catalog,datasets,env,runs,sandbox,compare,comparison,trials}.rs`.

Overall verdict: **the most faithful port among the AI pages.** The trainer is the Qt file itself (`runs.rs:27` `include_str!("../../../../../resources/ml/train.py")`, lock files likewise `env.rs:30-31`), so every algorithm, metric, reference (no-skill, persistence, HAR/EWMA), walk-forward, after-cost trading evaluation and RL simulation is the same Python code. The catalogue is copied entry for entry (25 algorithms, same ranges and defaults). A script check of every `translate("ai", …)` string: 322 in MlPage.cpp, only 3 missing in Cross; 81 `T("…")` in MlCompareView.cpp, none missing; 24 in Datasets.cpp, 5 in Environment.cpp, 19 in Runs.cpp, none missing except the Qt "macOS only" refusal. Cross goes **further** than Qt on Windows and Linux (Qt does not train there at all). The gaps are small: test hooks, CSV import passed as text, Windows/Linux paths never run, a few untranslated Cross-only errors.

## 1. Page inventory

| Item | Qt file:line | Cross file:line | Status |
|---|---|---|---|
| Header: title ML, subtitle, environment line (Python / scikit-learn / PyTorch / LightGBM / XGBoost versions, colours, tooltip of unavailable libs) | MlPage.cpp:936-971, 1302-1338 | MlPage.tsx:352-366, 680-698 | ✅ same texts and logic. Cross adds a first case: phones show `unsupported` text (ml.rs:153-178) |
| INSTALL / INSTALL PYTORCH / CANCEL with confirm dialogs (300 MB, 700 MB texts) | MlPage.cpp:946-967 | MlPage.tsx:368-379, 686 | ✅ |
| Install log line (pip's last line, green/red outcome) | MlPage.cpp:969-1005 | MlPage.tsx (installMsg, events ml-install-line / ml-install-done, ml.rs:18-20) | ✅ |
| Five family pills + description, `ml.family` setting | MlPage.cpp:974-996 | MlPage.tsx:163, 682-698 | ✅ |
| DATA: sources PRICES / MACRO / COT / CSV / TECHNICAL DATA | MlPage.cpp:1076 | MlPage.tsx:499 | ✅ (Underline pills in both) |
| Prices interval 1D/1W/1H; Technical data timeframes, rows 50k/200k/500k/1M, "order flow" box | MlPage.cpp:1083-1103 | MlPage.tsx:26-27, 505-525 | ✅ settings ml.marketTf / ml.marketRows / ml.orderFlow kept |
| Key list per source (instruments, economies, COT markets, Technical-data pairs) | MlPage.cpp:1406-1440 | ml.rs:221-245 `ml_sources` | ✅ |
| Data follows the selection (auto-load), LOAD button | MlPage.cpp:1236-1259 | MlPage.tsx:280-287, 514 | ✅ |
| CHOOSE FILE… (CSV) | MlPage.cpp:1249-1259 (QFileDialog → path, file copied by Datasets) | MlPage.tsx:510, 293-296; ml.rs:450 `ml_dataset_import(name, text)`; datasets.rs:1098 | ⚠️ the webview reads the file as a UTF-8 **string** and sends it whole over IPC: a non-UTF-8 file (Latin-1 CSV) gets replacement characters; a large file (hundreds of MB) goes through JS memory and JSON. Qt reads the bytes from disk. Picker title "A CSV file with a header row" not used (HTML input) |
| "Pick a source and LOAD it." placeholder | MlPage.cpp:1112 | — | ⚠️ missing hint text (cosmetic) |
| Target, transform (8 transforms incl. realized vol / range / size of move / big move), horizon 0-250, hint texts per family | MlPage.cpp:1116-1135, 1590-1636 | MlPage.tsx:298-347; catalog.rs TRANSFORMS | ✅ texts identical |
| Features list, ALL / NONE, levels unticked by default, choice kept across loads, target column excluded at same row | MlPage.cpp:1136-1150, 1478-1542 | MlPage.tsx:240-252, 310-323 | ✅ |
| Lags 0-10 | MlPage.cpp:1152 | MlPage.tsx:559 | ✅ |
| MODEL: algorithm list per family, disabled when lib missing, "needs PyTorch" | MlPage.cpp:1162, 1360-1370, 1325-1335 | MlPage.tsx:570-576 | ✅ |
| Parameters from the catalogue (int / decimal / choice / text) | MlPage.cpp:1637-1668 | MlPage.tsx (Spin / Select, params) | ✅ |
| VALIDATION: test % 5-50, CV folds 0-10, task auto/classification/regression, one cut / walk-forward 5 / 10 (folds disabled with WF) | MlPage.cpp:1176-1199 | MlPage.tsx:594-612 | ✅ |
| NAME (default name) | MlPage.cpp:1202-1205, 1727-1729 | MlPage.tsx:410-411, 614; ml.rs:466 | ✅ |
| TRAIN / STOP, blocking reasons in order, progress bar, "Training "%1": %2", sandbox note | MlPage.cpp:1676-1739 | MlPage.tsx:383-418, 618-620 | ✅ same checks, same order; Cross adds the phone reason first |
| Job JSON sent to train.py (family, target, target_transform, horizon, features, lags, algorithm, params, test_size, cv_folds, task, seed 42, date_column, validation/wf_folds) | MlPage.cpp:1715-1725 | MlPage.tsx:399-405 | ✅ identical |
| Default cost_bp by market (15 Binance, 2 forex, 5 other) | Runs.cpp:200-207 | runs.rs:405 `default_cost_bp` | ✅ |
| RUNS: list (state, name, data set, by), tick boxes, ⌘/Ctrl-click tick | MlPage.cpp:204-345 | MlPage.tsx:638-670 | ✅ |
| DELETE (confirm), FOLDER (open in Finder) | MlPage.cpp:1221-1222 | MlPage.tsx:633-634; ml.rs:481 `ml_folder` (tauri opener, desktop only) | ✅ FOLDER disabled on phones |
| COMPARE / COMPARE (n): ticked, or similar runs; messages (none / not done / fewer than 2) | MlPage.cpp:1757-1812 | MlPage.tsx:437-461, 629; ml.rs:496-510 | ✅ (Cross counts "finished" by run state, Qt by `gather()` items: same in practice) |
| Comparison report (SAME MARKET / SEVERAL MARKETS tables, verdicts, Bonferroni, bootstrap p, PBO, excluded runs and why), open a run, ‹ BACK TO THE COMPARISON | MlCompareView.cpp (all), MlPage.cpp:1813-1842, 1854 | Compare.tsx (all), Results.tsx:481 | ✅ all 81 strings present |
| Supervised result: metrics table TEST/TRAINING/NO SKILL, persistence, references, walk-forward line, CV, importances bars, confusion matrix, latest prediction, prediction chart, trading after costs vs constant | MlPage.cpp:1843-2031, 1543-1589 | Results.tsx:37-73, 99-222; charts.tsx PredChart:80, ImportanceBars:322 | ✅ |
| Unsupervised result: groups table, regime strip, scatter map (groups / anomaly / time), score line, k-scan, PCA components | MlPage.cpp:2032-2189, 521-925 | Results.tsx:234-359; charts.tsx:109-200, 294 | ✅ |
| Reinforcement result: equity chart, RL curve per episode | MlPage.cpp:2190-2277, 756-885 | Results.tsx:360-423; charts.tsx:229, 262 | ✅ |
| Semi-supervised block | MlPage.cpp:2278-2306 | Results.tsx:74-98 | ✅ |
| Self-supervised result: loss chart, probe vs raw features, unusual windows | MlPage.cpp:2307-2391 | Results.tsx:424-474; charts.tsx:203 | ✅ |
| Live curve of a running training (event "point": cv_mae, loss, return), read back from log.txt for older runs | Runs.h `points`, `withPoints` | runs.rs:257-290; charts.tsx:348 `LiveCurve`; event ml-run | ✅ |
| Layout modes Desktop / Phone (< 1210 px) / Short (< 420 px high), DATA/MODEL/RUNS bar, `ml.section`, finger-size targets, families strip scrolled to the chosen one | MlPage.cpp:2385-2600 | MlPage.tsx:25, 106, 492, Ml.css | ✅ same thresholds (never checked on screen in Cross) |
| Test hooks | MlPage.cpp:5-9, 2616-2720: DW_ML_INSTALL, FAMILY, LOAD, TRAIN, RUN, COMPARE, COMPARE_SCROLL, COMPARE_OPEN, PICK, UNTICK, SECTION | MlPage.tsx:10-11, 163-165, 465-477: ?ml-family, ?ml-section, ?ml-run, ?ml-compare | ⚠️ 7 of 11 missing: INSTALL, LOAD, TRAIN, PICK, UNTICK, COMPARE_SCROLL, COMPARE_OPEN, so the Qt end-to-end screenshot recipes (load → train, pick-while-loading race) cannot be replayed in Cross |
| CLI `--complete-ml-references` (no window) | main.cpp:81-89 | — | ❌ missing (developer tool only) |
| Translations | context "ai" | `t("ai", …)` from fr.json; Cross-only texts in fr-cross.json | ⚠️ the phone refusal is translated; **sandbox errors are plain English Strings** (sandbox.rs:192 "Landlock: …", 207 "This Linux kernel has no Landlock…", 286-325 AppContainer / ACL errors) |

## 2. Services

| Item | Qt file:line | Cross file:line | Status |
|---|---|---|---|
| Catalogue: 25 algorithms (8 supervised, 8 unsupervised, 3 semi, 3 self/PyTorch, 3 RL), params, `needs` | Catalog.cpp:5-79 | catalog.rs:66-150 (test at 168 counts them) | ✅ identical, entry by entry |
| Trainer script | resources/ml/train.py | embedded unchanged, runs.rs:27, 309-315 | ✅ same file |
| Lock files, pip `--only-binary=:all: --require-hashes` | Environment.cpp:127-133 | env.rs:30-31, 330-450 | ✅; Linux adds `--no-deps` (env.rs:13-15, 380) because the lock lists the macOS / Windows dependency sets only |
| Find Python 3.11+ | Environment.cpp:34-46: macOS paths only (python.org framework, Homebrew) | env.rs:173-200: macOS same; Windows %LOCALAPPDATA%\Programs\Python and Program Files; Linux /usr/bin, /usr/local/bin | ✅ macOS same; Cross extends to Windows / Linux |
| Venv layout | `<data>/ml/venv/bin/python` | env.rs:117-118 (`Scripts\python.exe` on Windows) | ✅ |
| libomp detection for LightGBM / XGBoost | Runs.cpp:174 | runs.rs:327-378 `sandbox_reads` | ✅ |
| Run folder: run.json, log.txt, stderr.txt, work/{job.json, result.json, predictions.csv, model.joblib…}; older runs work == dir; run_file refuses symbolic links | Runs.h:1-15, Runs.cpp | runs.rs:1-27, 155-240 | ✅ same files; run.json adds `error_tr` (Qt ignores extra keys) |
| Data set read in place, read-only (not copied) | Runs.cpp | runs.rs:452-471 | ✅ |
| One training at a time; AI-started run stopped after 30 min | Runs.h:89, Runs.cpp | runs.rs:28, 584-590 | ✅ |
| OMP_NUM_THREADS 4 (training) / 2 (references), LANG | Runs.cpp:248, 375 | runs.rs:380-386 | ✅ |
| References completed later (train.py --refs), 20 s after launch | Runs.cpp:86, 339-399 | ml.rs:104-121, runs.rs:713 | ✅ |
| Data sets: Prices (Yahoo, by dates since range=max gives monthly bars), Macro, COT (+ futures close), CSV, Technical data (rows, warm-up, order-flow columns, as-of cut for evaluation) | Datasets.h:1-30, Datasets.cpp | datasets.rs:1-20, 758-1095 | ✅ |
| 5 GB cap, oldest data sets pruned, never the one training; .meta.json | Datasets.h:46 | datasets.rs:33, 388-418 | ✅ |
| Statistics: balanced accuracy, MAE, common rows, paired moving-block bootstrap (same mt19937 so the same p-values), Bonferroni, PBO (CSCV), row scores | Compare.h / Compare.cpp | compare.rs:16-330 (Mt19937 at 165) | ✅ |
| Comparison: choose / gather / similar_to / build / to_text (agents' text) | Comparison.h | comparison.rs:626-1118 | ✅ |
| Trial registry `<data>/trials/trials.sqlite` (record_trial, record_trials at launch) | src/trials/Registry.h, Comparison.cpp | trials.rs, comparison.rs:973-1033, ml.rs:108 | ✅ |

## 3. Per platform

| Platform | Qt (native) | Cross |
|---|---|---|
| macOS | Full: install, train in `sandbox-exec`, view, compare | Full: same `sandbox-exec` profile (sandbox.rs:45-60, unit test `macos_profile_is_the_qt_one` sandbox.rs:564). End-to-end test exists (`ml::tests::install_and_train_end_to_end`, `#[ignore]`) |
| Windows | **No ML**: `findPython` looks only at macOS paths, so the page says "no Python 3.11+"; `Runs::start` refuses: "Trainings run in a sandbox that exists only on macOS for now." (Runs.cpp:209-213) | **More than Qt, never run**: python.org Python found, venv, pip with hashes, training in an AppContainer with no capabilities + job object + ACL grants revoked after (sandbox.rs:238-560). Compile-only per the porter notes: never run on a real Windows machine |
| Linux | — (no Qt Linux build) | Install with `--no-deps`; training under Landlock (refused on kernels without it; TCP blocked only on ABI 4 / Linux 6.7+, **UDP not covered**, sandbox.rs:6-9). PyTorch's Linux wheel may fail to import (CUDA libs), which the probe reports. Never run |
| iOS | View only in theory: dw::Process always fails, so no Python and no training; page shows "no Python 3.11+ on this computer: install it from python.org" (misleading) | View only: `sandbox::unsupported()` (sandbox.rs:62-65) → "Trainings run on a computer: open Deepwater on macOS, Windows or Linux…"; INSTALL hidden, TRAIN and FOLDER disabled |
| Android | — | Same as iOS |

On phones, "view the runs" means the runs on that phone's own disk: neither app syncs runs from a computer, so in practice the list is empty on both.

## 4. Gaps, most important first

1. **Windows / Linux training never run** (⚠️, medium to verify). Cross adds what Qt lacks (Qt cannot train on Windows), but the AppContainer + ACL + job-object path and the Landlock path have only been compiled. The first real run needs: python.org install found, venv `Scripts\python.exe` started inside the AppContainer (the launcher starts the base interpreter, which needs the one-time ACL grant), pip `--no-deps` on Linux giving an importable set, PyTorch on Linux. Size: medium (a session on each OS + fixes).
2. **CSV import as text over IPC** (⚠️, small). Encoding loss on non-UTF-8 files and memory cost on big files. Fix: Tauri dialog plugin path → Rust reads the bytes (the desktop has a path; mobile can keep the text). Size: small.
3. **Test hooks missing** (⚠️, small): DW_ML_LOAD / TRAIN / PICK / UNTICK / INSTALL / COMPARE_SCROLL / COMPARE_OPEN have no `?ml-…` equivalent, so the Qt screenshot and regression recipes (the AUD/CHF "trained on the wrong data" race) cannot be replayed. Size: small.
4. **Sandbox errors untranslated** (⚠️, small): Landlock / AppContainer / ACL errors are raw English `String`s (sandbox.rs:192-347), shown as is in French. Size: small.
5. **Linux network isolation partial** (⚠️, small to document / medium to fix): UDP is not blocked, and neither is TCP before Linux 6.7, while the page still says "no network". Size: small to word the note per kernel; medium to add seccomp.
6. **Cosmetic**: the "Pick a source and LOAD it." hint is missing; the "no Python… python.org" advice on Linux (distribution package more apt). Size: small.
7. **`--complete-ml-references` CLI** missing (❌, developer tool only). Size: small.

No Qt ML feature is missing in Cross: all five families, the 25 algorithms, walk-forward, PBO, after-cost trading evaluation, HAR/EWMA volatility references, COMPARE (both modes), trial registry, live curves and references completion are there.

## 5. What I could not establish

- Whether any of it renders right: the Cross AI pages were never checked on screen (porter notes). Includes canvas charts at devicePixelRatio, phone and short layouts, the comparison tables in compact mode.
- Whether Windows / Linux install and training work (only read, never run; the CI builds those targets but runs no ML).
- Whether the `#[ignore]` macOS end-to-end test (`ml::tests::install_and_train_end_to_end`) was ever run, and what it gave.
- Behaviour with very large CSV imports through the webview (the IPC size limit was not measured).
