//! On-device EN→FR translation of headlines and article text (the Qt app's news::Translate): Apple's Translation
//! framework through the `dw-translate` helper process (crates/dw-translate-helper, a Tauri sidecar on macOS), one JSON
//! object per line, four texts in flight at once. Results are cached on disk in the Qt app's file and format
//! (`paths::cache("news")/translate-en-fr.json`, `[[en, fr], …]` oldest first, capped at 6000; older files: an object),
//! so translations carry over. When the French pack is not downloaded the state is MissingPack and nothing is
//! translated: pages show the English text and say so. Where the helper cannot run (other systems, macOS < 15, the
//! helper missing) the state says so (NoHelper / Unsupported) and `translate` hands the originals back.
//! Event `translate` (the state view) when the state changes and as translations arrive.
use dw_core::i18n::tr;
use dw_core::paths;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};

/// Texts handed to the helper at once (it translates them one by one).
const IN_FLIGHT: usize = 4;
/// Translations kept (headlines come and go): the oldest are dropped past MAX_CACHED + 10 %.
const MAX_CACHED: usize = 6000;
/// A `translate` call gives up waiting after this (what arrived is returned, the rest stays queued).
const WAIT: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum State {
    Starting,
    Ready,
    MissingPack,
    Unsupported,
    NoHelper,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateState {
    /// "Starting" | "Ready" | "MissingPack" | "Unsupported" | "NoHelper" | "Failed".
    pub state: State,
    /// One line for tooltips / captions, in the interface language (Qt stateText()).
    pub text: String,
    /// Ready or Starting: the pages may show French (Qt usable()).
    pub usable: bool,
    /// A translator runs on this system (not NoHelper / Unsupported).
    pub available: bool,
    /// Texts queued or being translated (Qt pending()).
    pub pending: usize,
}

#[derive(Default)]
struct Inner {
    state: Option<State>,
    cache: HashMap<String, String>,
    /// cache keys, oldest first
    order: VecDeque<String>,
    queue: VecDeque<String>,
    inflight: HashMap<i64, String>,
    failed: HashSet<String>,
    next_id: i64,
    /// lines to the helper's stdin (Some once started)
    tx: Option<mpsc::UnboundedSender<String>>,
    /// ends the helper ([`stop`]; macOS)
    kill: Option<tokio::sync::oneshot::Sender<()>>,
    started: bool,
    save_due: bool,
    last_event: Option<Instant>,
}

impl Inner {
    fn state(&self) -> State {
        self.state.unwrap_or(State::Starting)
    }
    fn usable(&self) -> bool {
        matches!(self.state(), State::Ready | State::Starting)
    }
    fn remember(&mut self, en: &str, fr: &str) {
        if en.is_empty() {
            return;
        }
        if !self.cache.contains_key(en) {
            self.order.push_back(en.to_string());
        }
        self.cache.insert(en.to_string(), fr.to_string());
        if self.order.len() > MAX_CACHED + MAX_CACHED / 10 {
            let drop = self.order.len() - MAX_CACHED;
            for k in self.order.drain(..drop) {
                self.cache.remove(&k);
            }
        }
    }
    fn load(&mut self, bytes: &[u8]) {
        match serde_json::from_slice::<serde_json::Value>(bytes).unwrap_or_default() {
            serde_json::Value::Array(a) => {
                for p in a {
                    if let Some(pair) = p.as_array().filter(|p| p.len() == 2) {
                        self.remember(pair[0].as_str().unwrap_or(""), pair[1].as_str().unwrap_or(""));
                    }
                }
            }
            // files written before 2026-11-16: an object, no order
            serde_json::Value::Object(o) => {
                for (k, v) in o {
                    self.remember(&k, v.as_str().unwrap_or(""));
                }
            }
            _ => {}
        }
    }
    fn to_json(&self) -> Vec<u8> {
        let a: Vec<[&str; 2]> = self.order.iter().map(|en| [en.as_str(), self.cache.get(en).map(String::as_str).unwrap_or("")]).collect();
        serde_json::to_vec(&a).unwrap_or_default()
    }
    /// Queues the texts not cached, failed or already asked; true when any is new.
    fn enqueue(&mut self, want: &[String]) -> bool {
        let busy: HashSet<String> = self.queue.iter().chain(self.inflight.values()).cloned().collect();
        let mut added = false;
        for t in want {
            if !busy.contains(t) && !self.queue.contains(t) {
                self.queue.push_back(t.clone());
                added = true;
            }
        }
        added
    }
    /// Lines to send now (up to IN_FLIGHT texts at the helper).
    fn pump(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        if self.state() != State::Ready {
            return out;
        }
        while self.inflight.len() < IN_FLIGHT {
            let Some(t) = self.queue.pop_front() else { break };
            self.next_id += 1;
            let id = self.next_id;
            out.push(serde_json::json!({"id": id, "text": t}).to_string());
            self.inflight.insert(id, t);
        }
        out
    }
    /// One line of the helper; returns (state changed, a translation arrived).
    fn consume(&mut self, line: &str) -> (bool, bool) {
        let Ok(o) = serde_json::from_str::<serde_json::Value>(line) else { return (false, false) };
        if let Some(s) = o.get("status").and_then(|s| s.as_str()) {
            self.state = Some(match s {
                "installed" => State::Ready,
                "supported" => State::MissingPack,
                _ => State::Unsupported,
            });
            if self.state() != State::Ready {
                self.queue.clear();
            }
            return (true, false);
        }
        let id = o.get("id").and_then(|i| i.as_i64()).unwrap_or(0);
        let Some(src) = self.inflight.remove(&id) else { return (false, false) };
        match o.get("text").and_then(|t| t.as_str()) {
            Some(fr) => {
                self.remember(&src, fr);
                (false, true)
            }
            None => {
                self.failed.insert(src);
                (false, false)
            }
        }
    }
    /// The helper ended (or could not start).
    #[cfg_attr(target_os = "ios", allow(dead_code))] // (iOS: the translator is part of the app, it does not end)
    fn ended(&mut self) {
        if self.usable() {
            self.state = Some(State::Failed);
        }
        self.inflight.clear();
        self.queue.clear();
        self.tx = None;
        self.kill = None;
    }
    /// The helper ended by [`stop`]: started again by the next request (its status line first).
    #[cfg_attr(target_os = "ios", allow(dead_code))]
    fn stopped(&mut self) {
        if self.state() == State::Ready {
            self.state = Some(State::Starting);
        }
        self.inflight.clear();
        self.queue.clear();
        self.tx = None;
        self.kill = None;
        self.started = false;
    }
    fn done(&self, texts: &[String]) -> bool {
        !self.usable() || texts.iter().all(|t| self.cache.contains_key(t) || self.failed.contains(t))
    }
    fn view(&self) -> TranslateState {
        let s = self.state();
        TranslateState { state: s, text: state_text(s), usable: self.usable(), available: !matches!(s, State::NoHelper | State::Unsupported), pending: self.queue.len() + self.inflight.len() }
    }
}

fn cache_file() -> std::path::PathBuf {
    paths::cache("news").join("translate-en-fr.json")
}

/// The major version of macOS (0 elsewhere or unknown).
fn macos_major() -> u32 {
    if !cfg!(target_os = "macos") {
        return 0;
    }
    std::process::Command::new("sysctl")
        .args(["-n", "kern.osproductversion"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().split('.').next().and_then(|m| m.parse().ok()))
        .unwrap_or(0)
}

/// Before any request: what can run here (the Qt app found out on its first request; the answer is the same).
fn initial_state() -> State {
    // iOS: the translator is part of the app; it tells iOS 26 (or a missing pack) apart once started
    if cfg!(target_os = "ios") {
        return State::Starting;
    }
    if cfg!(target_os = "android") {
        return State::Unsupported;
    }
    if !cfg!(target_os = "macos") || dw_translate_helper::path().is_none() {
        return State::NoHelper;
    }
    let m = macos_major();
    if m != 0 && m < 15 {
        return State::Unsupported;
    }
    State::Starting
}

fn inner() -> &'static Mutex<Inner> {
    static I: OnceLock<Mutex<Inner>> = OnceLock::new();
    I.get_or_init(|| {
        let mut i = Inner::default();
        if let Ok(b) = std::fs::read(cache_file()) {
            i.load(&b);
        }
        i.state = Some(initial_state());
        Mutex::new(i)
    })
}

/// Bumped on every change (state, arrivals): the waiting `translate` calls look again.
fn generation() -> &'static watch::Sender<u64> {
    static G: OnceLock<watch::Sender<u64>> = OnceLock::new();
    G.get_or_init(|| watch::channel(0).0)
}

fn changed(state_changed: bool, progressed: bool) {
    generation().send_modify(|g| *g += 1);
    let view = {
        let mut i = inner().lock();
        let idle = i.queue.is_empty() && i.inflight.is_empty();
        // arrivals: at most ~3 events a second, and one when the work is done
        if !state_changed && progressed && !idle && i.last_event.map(|t| t.elapsed() < Duration::from_millis(300)).unwrap_or(false) {
            return;
        }
        if !state_changed && !progressed {
            return;
        }
        i.last_event = Some(Instant::now());
        i.view()
    };
    dw_core::events::emit("translate", view);
}

fn schedule_save() {
    let mut i = inner().lock();
    if i.save_due {
        return;
    }
    i.save_due = true;
    tokio::spawn(async {
        tokio::time::sleep(Duration::from_secs(3)).await;
        let bytes = {
            let mut i = inner().lock();
            i.save_due = false;
            i.to_json()
        };
        let _ = tokio::task::spawn_blocking(move || paths::write_atomic(&cache_file(), &bytes)).await;
    });
}

fn send(lines: Vec<String>) {
    if lines.is_empty() {
        return;
    }
    let tx = inner().lock().tx.clone();
    if let Some(tx) = tx {
        for l in lines {
            let _ = tx.send(l);
        }
    }
}

/// Starts the helper once (Qt start()).
fn start() {
    {
        let mut i = inner().lock();
        if i.started || !i.usable() {
            return;
        }
        i.started = true;
    }
    #[cfg(target_os = "ios")]
    start_in_app();
    #[cfg(not(target_os = "ios"))]
    start_helper();
}

/// One line from the translator: the status, or an answer; the next texts go out.
fn on_line(line: &str) {
    let (st, got) = inner().lock().consume(line);
    if got {
        schedule_save();
    }
    let next = inner().lock().pump();
    send(next);
    changed(st, got || st);
}

/// iOS: the translator runs inside the app (the Qt app's DWTranslateIOS.swift, linked by dw-translate-helper), with the
/// helper's line protocol: its lines come from its own threads and are handled on the runtime.
#[cfg(target_os = "ios")]
fn start_in_app() {
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    inner().lock().tx = Some(tx);
    tokio::spawn(async move {
        while let Some(line) = rx.recv().await {
            dw_translate_helper::ios::request(&line);
        }
    });
    let (ltx, mut lrx) = mpsc::unbounded_channel::<String>();
    dw_translate_helper::ios::start(move |l| {
        let _ = ltx.send(l);
    });
    tokio::spawn(async move {
        while let Some(line) = lrx.recv().await {
            on_line(&line);
        }
    });
}

/// The dw-translate helper process (macOS).
#[cfg(not(target_os = "ios"))]
fn start_helper() {
    let Some(exe) = dw_translate_helper::path() else {
        inner().lock().state = Some(State::NoHelper);
        changed(true, false);
        return;
    };
    let mut cmd = tokio::process::Command::new(exe);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console window (the Qt app's QProcess)
    let child = cmd
        .args(["en", "fr"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            log::warn!("dw-translate did not start: {e}");
            inner().lock().ended();
            changed(true, false);
            return;
        }
    };
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let (ktx, mut krx) = tokio::sync::oneshot::channel::<()>();
    {
        let mut i = inner().lock();
        i.tx = Some(tx);
        i.kill = Some(ktx);
    }
    let mut stdin = child.stdin.take();
    let stdout = child.stdout.take();
    tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        while let Some(line) = rx.recv().await {
            let Some(w) = stdin.as_mut() else { break };
            if w.write_all(format!("{line}\n").as_bytes()).await.is_err() || w.flush().await.is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        use tokio::io::AsyncBufReadExt;
        let _guard = dw_core::procs::track(child.id());
        let mut stop = false;
        if let Some(out) = stdout {
            let mut lines = tokio::io::BufReader::new(out).lines();
            loop {
                tokio::select! {
                    l = lines.next_line() => match l {
                        Ok(Some(line)) => on_line(&line),
                        _ => break,
                    },
                    _ = &mut krx => {
                        stop = true;
                        break;
                    }
                }
            }
        }
        let _ = child.kill().await;
        if stop {
            inner().lock().stopped();
        } else {
            inner().lock().ended();
        }
        changed(true, false);
    });
}

/// iOS (the Qt app's Translate::stateText under Q_OS_IOS).
#[cfg(target_os = "ios")]
fn state_text(s: State) -> String {
    match s {
        State::Ready => tr("news", "Translated on this device (Apple Translation)"),
        State::Starting => tr("news", "Starting the on-device translator…"),
        State::MissingPack => tr("news", "French language not downloaded: Settings › Apps › Translate › Downloaded Languages. Showing the original English."),
        State::Unsupported => tr("news", "English → French translation needs iOS 26 or later on this device. Showing the original English."),
        State::NoHelper | State::Failed => tr("news", "The on-device translator stopped. Showing the original English."),
    }
}

#[cfg(not(target_os = "ios"))]
fn state_text(s: State) -> String {
    match s {
        State::Ready => tr("news", "Translated on this Mac (Apple Translation)"),
        State::Starting => tr("news", "Starting the on-device translator…"),
        State::MissingPack => tr(
            "news",
            "French language pack not installed: System Settings › General › Language & Region › Translation Languages. Showing the original English.",
        ),
        // Android: no on-device translator Deepwater can use (no Apple Translation)
        State::Unsupported if cfg!(target_os = "android") => {
            tr("news", "English → French translation is not available on this device. Showing the original English.")
        }
        State::Unsupported => tr("news", "English → French translation is not available on this Mac. Showing the original English."),
        State::NoHelper => tr("news", "Translation helper (dw-translate) missing from the app. Showing the original English."),
        State::Failed => tr("news", "The on-device translator stopped. Showing the original English."),
    }
}

pub fn state() -> TranslateState {
    inner().lock().view()
}

/// Ends the helper process (the daemon, once its preload is done: the translator holds its memory only while it works).
/// The next request starts it again. Nothing on iOS (the translator is part of the app).
pub fn stop() {
    let k = inner().lock().kill.take();
    if let Some(k) = k {
        let _ = k.send(());
    }
}

/// Writes the translations to disk now (the daemon, before it may be ended).
pub fn flush() {
    let bytes = inner().lock().to_json();
    let _ = paths::write_atomic(&cache_file(), &bytes);
}

/// Whether a translator can run here (state not NoHelper / Unsupported / MissingPack / Failed).
pub fn usable() -> bool {
    inner().lock().usable()
}

/// Of these texts, those with no translation yet (none cached, none failed).
pub fn missing(texts: &[String]) -> Vec<String> {
    let i = inner().lock();
    let mut seen = HashSet::new();
    texts.iter().map(|t| t.trim().to_string()).filter(|t| !t.is_empty() && !i.cache.contains_key(t) && !i.failed.contains(t) && seen.insert(t.clone())).collect()
}

/// The cached translation of each text ("" when not translated).
pub fn cached(texts: &[String]) -> Vec<String> {
    let i = inner().lock();
    texts.iter().map(|t| i.cache.get(t.trim()).cloned().unwrap_or_default()).collect()
}

/// Translates each text into `lang` ("fr"): waits for the helper, then the translation of each text, or the original
/// where there is none (failed, no translator, another language).
pub async fn translate(texts: &[String], lang: &str) -> Vec<String> {
    if lang == "fr" {
        let want: Vec<String> = {
            let i = inner().lock();
            texts.iter().map(|t| t.trim().to_string()).filter(|t| !t.is_empty() && !i.cache.contains_key(t) && !i.failed.contains(t)).collect()
        };
        let usable = inner().lock().usable();
        if !want.is_empty() && usable {
            let mut rx = generation().subscribe();
            let added = inner().lock().enqueue(&want);
            start();
            let next = inner().lock().pump();
            send(next);
            if added {
                changed(false, true);
            }
            let _ = tokio::time::timeout(WAIT, async {
                loop {
                    if inner().lock().done(&want) {
                        break;
                    }
                    if rx.changed().await.is_err() {
                        break;
                    }
                }
            })
            .await;
        }
    }
    let i = inner().lock();
    texts.iter().map(|t| i.cache.get(t.trim()).cloned().unwrap_or_else(|| t.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> Inner {
        Inner { state: Some(State::Ready), ..Default::default() }
    }

    #[test]
    fn cache_file_formats() {
        let mut i = Inner::default();
        i.load(r#"[["Fed holds","La Fed maintient"],["Oil up","Le pétrole monte"],["bad"]]"#.as_bytes());
        assert_eq!(i.cache.len(), 2);
        assert_eq!(i.order.front().map(String::as_str), Some("Fed holds"));
        assert_eq!(String::from_utf8(i.to_json()).unwrap(), r#"[["Fed holds","La Fed maintient"],["Oil up","Le pétrole monte"]]"#);
        let mut o = Inner::default();
        o.load(br#"{"CPI rises":"L'IPC augmente"}"#);
        assert_eq!(o.cache.get("CPI rises").map(String::as_str), Some("L'IPC augmente"));
    }

    #[test]
    fn cache_is_capped_oldest_first() {
        let mut i = Inner::default();
        for k in 0..(MAX_CACHED + MAX_CACHED / 10 + 1) {
            i.remember(&format!("t{k}"), "x");
        }
        assert_eq!(i.order.len(), MAX_CACHED);
        assert!(!i.cache.contains_key("t0"));
        assert!(i.cache.contains_key(&format!("t{}", MAX_CACHED + MAX_CACHED / 10)));
        // updating an entry keeps its place
        i.remember(&format!("t{}", MAX_CACHED), "y");
        assert_eq!(i.order.len(), MAX_CACHED);
    }

    #[test]
    fn protocol() {
        let mut i = Inner::default();
        assert!(i.usable());
        i.enqueue(&["a".into(), "b".into(), "c".into(), "d".into(), "e".into(), "a".into()]);
        assert_eq!(i.queue.len(), 5);
        assert!(i.pump().is_empty(), "nothing sent before the status line");
        assert_eq!(i.consume(r#"{"status":"installed"}"#), (true, false));
        let sent = i.pump();
        assert_eq!(sent.len(), IN_FLIGHT);
        assert_eq!(sent[0], r#"{"id":1,"text":"a"}"#);
        assert_eq!(i.consume(r#"{"id":1,"text":"A"}"#), (false, true));
        assert_eq!(i.consume(r#"{"id":2,"error":"x"}"#), (false, false));
        assert!(i.failed.contains("b"));
        assert_eq!(i.pump().len(), 1);
        assert!(!i.done(&["a".into(), "c".into()]));
        i.consume(r#"{"id":3,"text":"C"}"#);
        assert!(i.done(&["a".into(), "b".into(), "c".into()]));
        assert_eq!(i.view().pending, 2);
        // an answer to an unknown id is ignored
        assert_eq!(i.consume(r#"{"id":99,"text":"?"}"#), (false, false));
    }

    #[test]
    fn missing_pack_and_end() {
        let mut i = Inner::default();
        i.enqueue(&["a".into()]);
        i.consume(r#"{"status":"supported"}"#);
        assert_eq!(i.state(), State::MissingPack);
        assert!(!i.usable() && i.queue.is_empty() && i.done(&["a".into()]));
        assert!(i.view().available);
        let mut r = ready();
        r.enqueue(&["a".into()]);
        r.pump();
        r.ended();
        assert_eq!(r.state(), State::Failed);
        assert!(r.inflight.is_empty());
        let mut u = Inner::default();
        u.consume(r#"{"status":"unsupported"}"#);
        assert!(!u.view().available);
    }

    #[test]
    fn helper_runs_here() {
        // The real helper on this Mac (skipped where it was not built or cannot run).
        let Some(exe) = dw_translate_helper::path() else { return };
        let out = std::process::Command::new(exe)
            .args(["en", "fr"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .and_then(|mut c| {
                use std::io::Write;
                let mut s = c.stdin.take().unwrap();
                writeln!(s, r#"{{"id":1,"text":"The Fed holds rates"}}"#)?;
                drop(s);
                c.wait_with_output()
            })
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let first = text.lines().next().unwrap_or("");
        assert!(first.starts_with(r#"{"status":""#), "{text}");
        if first.contains("installed") {
            assert!(text.lines().nth(1).unwrap_or("").contains(r#""id":1"#), "{text}");
        }
    }
}
