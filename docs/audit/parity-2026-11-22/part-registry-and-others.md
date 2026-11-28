## Source registry: Qt against Cross

How it was checked: a script (`scratchpad/audit/tools/reg.py`, `reg2.py`, output `reg.json`) read every `sources::Registrar` in the Qt `src/`. It also read every `sources::declare(Source {…})` and `d("id", …)` helper call in Cross `src-tauri/src/`, merged the declarations by id as both `declare()` functions do, and compared ids, hosts, paces, pages and access. The handful of differences the script reported were false alarms (number literals like `20_000`, page constants, a Qt host list held in a variable). I checked those by hand.

- **Ids:** Qt declares **68** sources statically, plus the user's webhook hosts at runtime (Alerts.cpp:436-444, SidePanel.cpp:704-712). Cross declares **all 68 under the same ids**: same publisher, hosts, pace and access, and the same runtime webhook join (charts/api/alerts.rs:77, :698). It has no extra real source; the only extra ids belong to unit tests (`srcp-test-*`, `t-merge`). Ids like `investing`, `cnbc` or `centralbanks` in Cross `news.rs:163-225` are news-feed entries (`FeedSource`), not sources.
- **Pages a source is listed under:** same. Both navigations have the same 26 sub-pages in the same order, so "Used by" and the graph's right column match.
- **All declared at launch on every platform:** `services/mod.rs:54-88` calls every `init()` with no `#[cfg]`, so the Sources tab lists the same 68 on desktop and mobile. Qt does the same with static registrars.
- **Keys and logins the Sources page manages:**

| Field | Qt | Cross |
|---|---|---|
| e-Stat application id (`keys.e-stat`) | MacroStore.cpp:39 | macro.rs:788-795 ✅ |
| Hugging Face token (`keys.huggingface`, optional) | ai/ModelHub.cpp:26-32 | ai/hub.rs:43 ✅ |
| Myfxbook email + password → session | positioning/Retail.cpp:21, 130-170 | retail.rs:120-135, 262-300 ✅ |

  Key sources with no field on the page are the same in both apps: `alpaca`, `polygon`, `oanda` (keys in `<data>/charts/feeds.json`) and the Account-type `discord-webhook`, `slack-webhook`, `telegram-bot`, `webhook` (set in Charts). Both show "No key saved…" for the three key sources. So **no key or login is missing in Cross**.
- **Key storage:** Qt keeps keys in QSettings (plist / registry). Cross keeps them in its JSON settings under the same names `keys.<name>` and refuses to hand `keys.*` / session / token values to the web view (core/settings.rs:66-71). I found no import of the Qt settings in `core/settings.rs`, so keys and the Myfxbook session typed in the Qt app probably have to be entered again in Cross. That is a migration question, not checked further.
