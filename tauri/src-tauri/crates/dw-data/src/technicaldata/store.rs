//! Data › Technical data: market bars on several timeframes in their own database,
//! <data>/technical-data/technical-data.sqlite (the Qt app's file and schema, port of src/technicaldata/TechnicalDataStore).
//!
//!   markets(id, symbol "BINANCE:BTCUSDT", source)
//!   bars(market, tf, t, o, h, l, c, v, qv, n, tbv, tbqv)   one closed bar; tf in seconds, t = open time (Unix s, UTC)
//!   pairs(market, spec, added)   what is recorded for a pair (spec.rs); only its bars are kept
//!   sync(market, tf, first, last, count, history_done, updated, start_req)
//!   gaps(market, tf, from_t, to_t, missing, checked)   holes between two stored bars, and whether they were asked again
//!   ind(market, tf, t, warm, c0 … cN)  indicator values of one bar: one column per indicator output any pair records
//!   ind_sync(market, tf, last, count, version)
//!   meta(k, v)   pairs_seeded, fx_seeded, collection_paused; the forex collector's cursors "fx.<what>:<market>"
//!   fp_days / fp_missing   footprint history (footprint.rs), depth_days / oi / oi_days / arch_missing (perp.rs)
//! Writes go to one worker thread in order (SQLite WAL lets reads go on meanwhile); reads are synchronous and use a
//! connection of their own per thread.
use super::dukascopy;
use super::perp::OiRow;
use super::spec::{column_names, default_forex_spec, default_spec, spec_from_json, spec_to_json, with_forex_hours};
use super::types::*;
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{mpsc, OnceLock};
use std::task::{Context, Poll};
use tokio::sync::broadcast;

/// What changed, for the collectors, the indicators and the page.
#[derive(Clone, Debug)]
pub enum StoreEvent {
    /// after a write that added or changed bars; from = the earliest bar added (a hole filled is in the past)
    Changed { market: String, tf: i32, from: i64 },
    IndicatorsChanged { market: String, tf: i32 },
    /// added, changed or removed (its data deleted when it had to be)
    PairsChanged(String),
    /// paused or resumed; "" = everything
    PausedChanged(String),
    BackfillDone { market: String, tf: i32 },
    /// a footprint day added (or days deleted: day 0)
    FootprintChanged { market: String, venue: String, day: i64 },
    /// "depth" / "oi": a day added
    ArchiveChanged { market: String, kind: String, day: i64 },
}

/// The page's push (coalesced: at most one every 250 ms per kind; the page also polls while shown).
pub fn notify_ui(kind: &str, market: &str, tf: i32) {
    static LAST: OnceLock<Mutex<HashMap<String, std::time::Instant>>> = OnceLock::new();
    let mut l = LAST.get_or_init(Default::default).lock();
    let now = std::time::Instant::now();
    if let Some(t) = l.get(kind) {
        if now.duration_since(*t).as_millis() < 250 {
            return;
        }
    }
    l.insert(kind.to_string(), now);
    dw_core::events::emit("technicaldata", serde_json::json!({ "kind": kind, "market": market, "tf": tf }));
}

const COLS: &str = "t, o, h, l, c, v, qv, n, tbv, tbqv";

fn schema(db: &Connection) {
    let _ = db.pragma_update(None, "journal_mode", "WAL");
    let _ = db.pragma_update(None, "synchronous", "NORMAL");
    let _ = db.pragma_update(None, "journal_size_limit", 67108864);
    for s in [
        "CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v TEXT)",
        "CREATE TABLE IF NOT EXISTS markets(id INTEGER PRIMARY KEY, symbol TEXT UNIQUE NOT NULL, source TEXT)",
        "CREATE TABLE IF NOT EXISTS bars(market INTEGER NOT NULL, tf INTEGER NOT NULL, t INTEGER NOT NULL, o REAL, h REAL, \
         l REAL, c REAL, v REAL, qv REAL, n INTEGER, tbv REAL, tbqv REAL, PRIMARY KEY(market, tf, t)) WITHOUT ROWID",
        "CREATE TABLE IF NOT EXISTS sync(market INTEGER NOT NULL, tf INTEGER NOT NULL, first INTEGER, last INTEGER, \
         count INTEGER, history_done INTEGER DEFAULT 0, updated INTEGER, PRIMARY KEY(market, tf))",
        "CREATE TABLE IF NOT EXISTS ind_sync(market INTEGER NOT NULL, tf INTEGER NOT NULL, last INTEGER, count INTEGER, \
         version TEXT, PRIMARY KEY(market, tf))",
        "CREATE TABLE IF NOT EXISTS gaps(market INTEGER NOT NULL, tf INTEGER NOT NULL, from_t INTEGER NOT NULL, to_t INTEGER, \
         missing INTEGER, checked INTEGER DEFAULT 0, PRIMARY KEY(market, tf, from_t))",
        "CREATE TABLE IF NOT EXISTS pairs(market INTEGER PRIMARY KEY, spec TEXT NOT NULL, added INTEGER)",
        "CREATE TABLE IF NOT EXISTS fp_days(market INTEGER NOT NULL, venue TEXT NOT NULL, day INTEGER NOT NULL, minutes INTEGER, \
         trades INTEGER, levels INTEGER, bytes INTEGER, zip_bytes INTEGER, built INTEGER, data BLOB, PRIMARY KEY(market, venue, day))",
        "CREATE TABLE IF NOT EXISTS fp_missing(market INTEGER NOT NULL, venue TEXT NOT NULL, day INTEGER NOT NULL, why TEXT, \
         checked INTEGER, PRIMARY KEY(market, venue, day))",
        "CREATE TABLE IF NOT EXISTS depth_days(market INTEGER NOT NULL, day INTEGER NOT NULL, samples INTEGER, bytes INTEGER, \
         zip_bytes INTEGER, built INTEGER, data BLOB, PRIMARY KEY(market, day))",
        "CREATE TABLE IF NOT EXISTS oi(market INTEGER NOT NULL, t INTEGER NOT NULL, oi REAL, oi_value REAL, top_acc REAL, \
         top_pos REAL, accounts REAL, taker REAL, PRIMARY KEY(market, t)) WITHOUT ROWID",
        "CREATE TABLE IF NOT EXISTS oi_days(market INTEGER NOT NULL, day INTEGER NOT NULL, rows INTEGER, zip_bytes INTEGER, \
         built INTEGER, PRIMARY KEY(market, day))",
        "CREATE TABLE IF NOT EXISTS arch_missing(market INTEGER NOT NULL, kind TEXT NOT NULL, day INTEGER NOT NULL, why TEXT, \
         checked INTEGER, PRIMARY KEY(market, kind, day))",
    ] {
        let _ = db.execute_batch(s);
    }
    // 2026-11-18: the first day a series was asked from
    let has_start = db
        .prepare("PRAGMA table_info(sync)")
        .and_then(|mut q| q.query_map([], |r| r.get::<_, String>(1)).map(|it| it.flatten().any(|n| n == "start_req")))
        .unwrap_or(false);
    if !has_start {
        let _ = db.execute_batch("ALTER TABLE sync ADD COLUMN start_req INTEGER DEFAULT 0");
    }
}

fn kline_of(r: &rusqlite::Row) -> rusqlite::Result<Kline> {
    let f = |i: usize| -> rusqlite::Result<f64> { Ok(r.get::<_, Option<f64>>(i)?.unwrap_or(0.0)) };
    Ok(Kline { t: r.get(0)?, o: f(1)?, h: f(2)?, l: f(3)?, c: f(4)?, v: f(5)?, qv: f(6)?, n: r.get::<_, Option<i64>>(7)?.unwrap_or(0), tbv: f(8)?, tbqv: f(9)? })
}
fn opt(v: f64) -> Option<f64> {
    if v.is_finite() {
        Some(v)
    } else {
        None
    }
}

// ------------------------------------------------------------------------------------------------ writer
#[derive(Clone, Debug, Default)]
struct Pair {
    tfs: HashSet<i32>,
    start: i64,
    paused: bool,
    cancelled: bool,
    fp: HashSet<String>,
    fp_start: i64,
    depth: bool,
    oi: bool,
}
fn pair_of(spec: &Value) -> Pair {
    let s = spec_from_json(spec);
    Pair {
        tfs: spec.get("timeframes").and_then(|v| v.as_array()).map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as i32).collect()).unwrap_or_default(),
        start: spec.get("start").and_then(|v| v.as_f64()).unwrap_or(0.0) as i64,
        paused: spec.get("paused").and_then(|v| v.as_bool()).unwrap_or(false),
        cancelled: spec.get("cancelled").and_then(|v| v.as_bool()).unwrap_or(false),
        fp: s.footprint.iter().cloned().collect(),
        fp_start: s.footprint_start,
        depth: s.depth,
        oi: s.open_interest,
    }
}
fn parse_spec(text: &str) -> Value {
    serde_json::from_str(text).ok().filter(|v: &Value| v.is_object()).unwrap_or(Value::Object(Default::default()))
}

pub struct Writer {
    db: Connection,
    pairs: HashMap<i64, Pair>,
    ind_have: HashSet<String>,
    gen: HashMap<String, i32>,
    all_paused: bool,
}

impl Writer {
    fn open(path: &PathBuf) -> Writer {
        let db = Connection::open(path).unwrap_or_else(|_| Connection::open_in_memory().unwrap());
        let _ = db.busy_timeout(std::time::Duration::from_secs(5));
        schema(&db);
        let mut w = Writer { db, pairs: HashMap::new(), ind_have: HashSet::new(), gen: HashMap::new(), all_paused: false };
        // the first pair, once: BTCUSDT as it was recorded before pairs could be chosen (a user who removes it keeps it removed)
        if w.meta_get("pairs_seeded").is_none() {
            let n: i64 = w.db.query_row("SELECT COUNT(*) FROM pairs", [], |r| r.get(0)).unwrap_or(0);
            if n == 0 {
                w.put_pair("BINANCE:BTCUSDT", &spec_to_json(&default_spec()));
            }
            w.put_meta("pairs_seeded", "1");
        }
        // the forex majors, once (Dukascopy, 5m to 1W from 2003)
        if w.meta_get("fx_seeded").is_none() {
            for i in dukascopy::majors() {
                let m = format!("{}{}", dukascopy::PREFIX, i.symbol);
                let has = w
                    .db
                    .query_row("SELECT 1 FROM pairs p JOIN markets k ON k.id = p.market WHERE k.symbol = ?", [&m], |_| Ok(()))
                    .optional()
                    .ok()
                    .flatten()
                    .is_some();
                if !has {
                    w.put_pair(&m, &spec_to_json(&default_forex_spec()));
                }
            }
            w.put_meta("fx_seeded", "1");
        }
        // on a phone, the collection starts paused, once (a new install or the first launch of 4.1.2): the seeded pairs'
        // whole history is gigabytes (measured on Android: 270 MB written and a core busy for 3.5 min in the first 5 min).
        // Data › Technical data resumes it; what was stored stays.
        if cfg!(any(target_os = "ios", target_os = "android")) && w.meta_get("mobile_paused").is_none() {
            w.put_meta("collection_paused", "1");
            w.put_meta("mobile_paused", "1");
        }
        w.load_pairs();
        w.all_paused = w.meta_get("collection_paused").as_deref() == Some("1");
        w
    }
    fn meta_get(&self, k: &str) -> Option<String> {
        self.db.query_row("SELECT v FROM meta WHERE k = ?", [k], |r| r.get::<_, Option<String>>(0)).optional().ok().flatten().flatten()
    }
    fn flagged(&self, flag: &str) -> Vec<String> {
        let mut out = vec![];
        if let Ok(mut q) = self.db.prepare("SELECT k.symbol, p.spec FROM pairs p JOIN markets k ON k.id = p.market") {
            if let Ok(rows) = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
                for (s, spec) in rows.flatten() {
                    if parse_spec(&spec).get(flag).and_then(|v| v.as_bool()).unwrap_or(false) {
                        out.push(s);
                    }
                }
            }
        }
        out
    }
    fn set_paused_flag(&mut self, symbol: &str, paused: bool, cancelled: bool) {
        let Some(id) = self.find_id(symbol) else { return };
        let Some(text) = self.db.query_row("SELECT spec FROM pairs WHERE market = ?", [id], |r| r.get::<_, String>(0)).optional().ok().flatten() else { return };
        let mut spec = parse_spec(&text);
        let o = spec.as_object_mut().unwrap();
        if paused {
            o.insert("paused".into(), Value::Bool(true));
        } else {
            o.remove("paused");
        }
        if cancelled {
            o.insert("cancelled".into(), Value::Bool(true));
        } else {
            o.remove("cancelled");
        }
        let _ = self.db.execute("UPDATE pairs SET spec = ? WHERE market = ?", params![super::qtjson::compact(&spec), id]);
        let p = self.pairs.entry(id).or_default();
        p.paused = paused;
        p.cancelled = cancelled;
    }
    fn set_all_paused_flag(&mut self, paused: bool) {
        self.all_paused = paused;
        self.put_meta("collection_paused", if paused { "1" } else { "0" });
    }
    // everything the pair downloaded goes; the pair stays, paused
    fn cancel_pair(&mut self, symbol: &str) {
        let Some(id) = self.find_id(symbol) else { return };
        let _ = self.db.execute_batch("BEGIN");
        for t in ["bars", "ind", "sync", "ind_sync", "gaps", "fp_days", "fp_missing", "depth_days", "oi", "oi_days", "arch_missing"] {
            if t == "ind" && !self.has_ind_table() {
                continue;
            }
            let _ = self.db.execute(&format!("DELETE FROM {t} WHERE market = ?"), [id]);
        }
        self.clear_meta(symbol);
        self.set_paused_flag(symbol, true, true);
        let _ = self.db.execute_batch("COMMIT");
    }
    fn has_ind_table(&self) -> bool {
        self.db.query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'ind'", [], |_| Ok(())).optional().ok().flatten().is_some()
    }
    fn load_pairs(&mut self) {
        self.pairs.clear();
        let rows: Vec<(i64, String)> = self
            .db
            .prepare("SELECT market, spec FROM pairs")
            .and_then(|mut q| q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map(|it| it.flatten().collect()))
            .unwrap_or_default();
        for (id, spec) in rows {
            self.pairs.insert(id, pair_of(&parse_spec(&spec)));
        }
    }
    fn put_pair(&mut self, symbol: &str, spec: &Value) {
        let id = self.market_id(symbol);
        let _ = self.db.execute(
            "INSERT INTO pairs(market, spec, added) VALUES(?, ?, ?) ON CONFLICT(market) DO UPDATE SET spec = excluded.spec",
            params![id, super::qtjson::compact(spec), chrono::Utc::now().timestamp_millis()],
        );
        self.pairs.insert(id, pair_of(spec));
    }
    fn find_id(&self, symbol: &str) -> Option<i64> {
        self.db.query_row("SELECT id FROM markets WHERE symbol = ?", [symbol], |r| r.get(0)).optional().ok().flatten()
    }
    // a pair records this timeframe: what is not one is not written (a page arriving after it was removed)
    fn wanted(&self, id: i64, tf: i32) -> bool {
        self.pairs.get(&id).map(|p| p.tfs.contains(&tf)).unwrap_or(false)
    }
    fn delete_series(&mut self, id: i64, tf: i32) {
        for t in ["bars", "ind", "sync", "ind_sync", "gaps"] {
            if t == "ind" && !self.has_ind_table() {
                continue;
            }
            let _ = self.db.execute(&format!("DELETE FROM {t} WHERE market = ? AND tf = ?"), params![id, tf]);
        }
    }
    // the bars before a later first day go; what is left is counted again
    fn trim_before(&mut self, id: i64, tf: i32, start: i64) {
        let _ = self.db.execute("DELETE FROM bars WHERE market = ? AND tf = ? AND t < ?", params![id, tf, start]);
        if self.has_ind_table() {
            let _ = self.db.execute("DELETE FROM ind WHERE market = ? AND tf = ? AND t < ?", params![id, tf, start]);
        }
        let _ = self.db.execute("DELETE FROM gaps WHERE market = ? AND tf = ? AND from_t < ?", params![id, tf, start]);
        let _ = self.db.execute("DELETE FROM ind_sync WHERE market = ? AND tf = ?", params![id, tf]); // the first bar moved: computed again
        let (first, count): (Option<i64>, i64) = self
            .db
            .query_row("SELECT MIN(t), COUNT(*) FROM bars WHERE market = ? AND tf = ?", params![id, tf], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap_or((None, 0));
        if count == 0 {
            self.delete_series(id, tf);
            return;
        }
        let mut s = self.state(id, tf);
        s.first = first.unwrap_or(0);
        s.count = count;
        s.start_req = start;
        self.put_state(id, tf, &s);
    }
    fn set_gen(&mut self, symbol: &str, gen: i32) {
        if gen >= 0 {
            let g = self.gen.entry(symbol.to_string()).or_insert(0);
            *g = (*g).max(gen);
        }
    }
    fn set_pair(&mut self, symbol: &str, spec_in: &Value) {
        // forex: 4h, 1D, 1W are made from the stored hours: 1h comes with them
        let mut spec = if dukascopy::is_forex(symbol) { spec_to_json(&with_forex_hours(spec_from_json(spec_in))) } else { spec_in.clone() };
        let id = self.market_id(symbol);
        // the pause is the store's (set_paused): a spec saved from the settings window keeps it as it is
        let was_p = self.pairs.get(&id).cloned().unwrap_or_default();
        {
            let o = spec.as_object_mut().unwrap();
            o.remove("paused");
            o.remove("cancelled");
            if was_p.paused {
                o.insert("paused".into(), Value::Bool(true));
            }
            if was_p.cancelled {
                o.insert("cancelled".into(), Value::Bool(true));
            }
        }
        let now = pair_of(&spec);
        let _ = self.db.execute_batch("BEGIN");
        if let Some(was) = self.pairs.get(&id).cloned() {
            for tf in &was.tfs {
                if !now.tfs.contains(tf) {
                    self.delete_series(id, *tf);
                }
            }
            // footprint: a market no longer recorded, or a later first day: its days go
            for v in &was.fp {
                if !now.fp.contains(v) {
                    self.delete_footprint(id, v, i64::MAX);
                }
            }
            if now.fp_start > was.fp_start {
                for v in &now.fp {
                    self.delete_footprint(id, v, now.fp_start);
                }
            }
            if was.depth && !now.depth {
                self.delete_archive(id, "depth");
            }
            if was.oi && !now.oi {
                self.delete_archive(id, "oi");
            }
            if now.start > was.start {
                for tf in now.tfs.clone() {
                    self.trim_before(id, tf, now.start);
                }
            }
            // forex, an earlier first day: Dukascopy's files go forward from it again; the minute series are made again
            if dukascopy::is_forex(symbol) && now.start < was.start {
                for tf in [60, 300, 900] {
                    self.delete_series(id, tf);
                }
                self.clear_meta(symbol);
            }
        }
        self.put_pair(symbol, &spec);
        let _ = self.db.execute_batch("COMMIT");
    }
    fn remove_pair(&mut self, symbol: &str) {
        let Some(id) = self.find_id(symbol) else { return };
        let _ = self.db.execute_batch("BEGIN");
        for t in ["bars", "ind", "sync", "ind_sync", "gaps", "pairs", "fp_days", "fp_missing", "depth_days", "oi", "oi_days", "arch_missing"] {
            if t == "ind" && !self.has_ind_table() {
                continue;
            }
            let _ = self.db.execute(&format!("DELETE FROM {t} WHERE market = ?"), [id]);
        }
        let _ = self.db.execute("DELETE FROM markets WHERE id = ?", [id]);
        self.clear_meta(symbol);
        let _ = self.db.execute_batch("COMMIT");
        self.pairs.remove(&id);
    }
    fn put_meta(&mut self, k: &str, v: &str) {
        let _ = self.db.execute("INSERT OR REPLACE INTO meta(k, v) VALUES(?, ?)", params![k, v]);
    }
    fn clear_meta(&mut self, symbol: &str) {
        let _ = self.db.execute("DELETE FROM meta WHERE k LIKE ?", [format!("%:{symbol}")]);
    }
    fn start_requested(&mut self, symbol: &str, tf: i32, start: i64) {
        let Some(id) = self.find_id(symbol) else { return };
        if !self.wanted(id, tf) {
            return;
        }
        let mut s = self.state(id, tf);
        s.start_req = start;
        self.put_state(id, tf, &s);
    }
    fn clear_indicators(&mut self, symbol: &str, tf: i32) {
        let Some(id) = self.find_id(symbol) else { return };
        let _ = self.db.execute_batch("BEGIN");
        if self.has_ind_table() {
            let _ = self.db.execute("DELETE FROM ind WHERE market = ? AND tf = ?", params![id, tf]);
        }
        let _ = self.db.execute("DELETE FROM ind_sync WHERE market = ? AND tf = ?", params![id, tf]);
        let _ = self.db.execute_batch("COMMIT");
    }
    fn market_id(&mut self, symbol: &str) -> i64 {
        if let Some(id) = self.find_id(symbol) {
            return id;
        }
        let _ = self.db.execute("INSERT INTO markets(symbol, source) VALUES(?, ?)", params![symbol, symbol.split(':').next().unwrap_or("")]);
        self.db.last_insert_rowid()
    }
    fn state(&self, id: i64, tf: i32) -> SyncState {
        read_state(&self.db, id, tf)
    }
    fn put_state(&mut self, id: i64, tf: i32, s: &SyncState) {
        let _ = self.db.execute(
            "INSERT INTO sync(market, tf, first, last, count, history_done, updated, start_req) VALUES(?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(market, tf) DO UPDATE SET first = excluded.first, last = excluded.last, count = excluded.count, \
             history_done = excluded.history_done, updated = excluded.updated, start_req = excluded.start_req",
            params![id, tf, s.first, s.last, s.count, s.history_done as i32, s.updated, s.start_req],
        );
    }
    /// (new rows, the earliest bar added)
    fn add(&mut self, symbol: &str, tf: i32, rows: &[Kline]) -> (i32, i64) {
        let mut min_new = 0i64;
        if rows.is_empty() {
            return (0, 0);
        }
        let Some(id) = self.find_id(symbol) else { return (0, 0) };
        if !self.wanted(id, tf) {
            return (0, 0);
        }
        if self.all_paused || self.pairs.get(&id).map(|p| p.paused).unwrap_or(false) {
            return (0, 0); // paused: a page still on its way is not written
        }
        let start = self.pairs.get(&id).map(|p| p.start).unwrap_or(0);
        let mut s = self.state(id, tf);
        if s.count == 0 {
            s.start_req = start;
        }
        let _ = self.db.execute_batch("BEGIN");
        let mut added = 0;
        {
            let mut exists = self.db.prepare_cached("SELECT 1 FROM bars WHERE market = ? AND tf = ? AND t = ?").unwrap();
            let mut up = self
                .db
                .prepare_cached(
                    "INSERT INTO bars(market, tf, t, o, h, l, c, v, qv, n, tbv, tbqv) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
                     ON CONFLICT(market, tf, t) DO UPDATE SET o = excluded.o, h = excluded.h, l = excluded.l, c = excluded.c, \
                     v = excluded.v, qv = excluded.qv, n = excluded.n, tbv = excluded.tbv, tbqv = excluded.tbqv",
                )
                .unwrap();
            for k in rows {
                if k.t < start {
                    continue; // before the pair's first day
                }
                let mut is_new = s.count == 0 || k.t > s.last || k.t < s.first;
                if !is_new {
                    // inside what is stored: a hole being filled, or a bar seen again
                    is_new = exists.query_row(params![id, tf, k.t], |_| Ok(())).optional().ok().flatten().is_none();
                }
                let _ = up.execute(params![id, tf, k.t, k.o, k.h, k.l, k.c, k.v, k.qv, k.n, k.tbv, k.tbqv]);
                if is_new {
                    added += 1;
                    if min_new == 0 || k.t < min_new {
                        min_new = k.t;
                    }
                    s.first = if s.count == 0 { k.t } else { s.first.min(k.t) };
                    s.last = if s.count == 0 { k.t } else { s.last.max(k.t) };
                    s.count += 1;
                }
            }
        }
        s.updated = chrono::Utc::now().timestamp_millis();
        self.put_state(id, tf, &s);
        let _ = self.db.execute_batch("COMMIT");
        (added, min_new)
    }
    fn history_done(&mut self, symbol: &str, tf: i32) {
        let Some(id) = self.find_id(symbol) else { return };
        if !self.wanted(id, tf) {
            return;
        }
        let mut s = self.state(id, tf);
        s.history_done = true;
        s.updated = chrono::Utc::now().timestamp_millis();
        self.put_state(id, tf, &s);
    }
    fn scan_gaps(&mut self, symbol: &str, tf: i32) -> Vec<Gap> {
        let mut found = vec![];
        let Some(id) = self.find_id(symbol) else { return found };
        if !self.wanted(id, tf) {
            return found;
        }
        let rows: Vec<(i64, i64)> = self
            .db
            .prepare("SELECT prev, t FROM (SELECT t, LAG(t) OVER (ORDER BY t) AS prev FROM bars WHERE market = ? AND tf = ?) WHERE prev IS NOT NULL AND t - prev > ?")
            .and_then(|mut q| q.query_map(params![id, tf, tf], |r| Ok((r.get(0)?, r.get(1)?))).map(|it| it.flatten().collect()))
            .unwrap_or_default();
        // forex: the weekend (and a daily bar's summer-time hour) is no hole; what is missing is a time nothing traded
        let fx = dukascopy::is_forex(symbol);
        for (from, to) in rows {
            let mut g = Gap { from, to, missing: 0, checked: false };
            if fx {
                let next = dukascopy::next_expected(g.from, tf);
                if g.to <= next {
                    continue;
                }
                g.missing = 1i64.max((g.to - next) / tf as i64);
            } else {
                g.missing = (g.to - g.from) / tf as i64 - 1;
            }
            found.push(g);
        }
        // keep the checked flags of holes already known; forget the ones filled since
        let checked: HashMap<i64, bool> = self
            .db
            .prepare("SELECT from_t, checked FROM gaps WHERE market = ? AND tf = ?")
            .and_then(|mut q| q.query_map(params![id, tf], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i32>>(1)?.unwrap_or(0) != 0))).map(|it| it.flatten().collect()))
            .unwrap_or_default();
        let _ = self.db.execute_batch("BEGIN");
        let _ = self.db.execute("DELETE FROM gaps WHERE market = ? AND tf = ?", params![id, tf]);
        for g in found.iter_mut() {
            g.checked = fx || checked.get(&g.from).copied().unwrap_or(false);
            let _ = self.db.execute(
                "INSERT INTO gaps(market, tf, from_t, to_t, missing, checked) VALUES(?, ?, ?, ?, ?, ?)",
                params![id, tf, g.from, g.to, g.missing, g.checked as i32],
            );
        }
        let _ = self.db.execute_batch("COMMIT");
        found
    }
    // the ind table holds these value columns: a new one is added (its rows NULL until computed), none is dropped
    fn ind_table(&mut self, columns: &[String]) {
        if self.ind_have.is_empty() {
            if let Ok(mut q) = self.db.prepare("PRAGMA table_info(ind)") {
                if let Ok(rows) = q.query_map([], |r| r.get::<_, String>(1)) {
                    for n in rows.flatten() {
                        self.ind_have.insert(n);
                    }
                }
            }
        }
        if self.ind_have.is_empty() {
            let cols: Vec<String> = columns.iter().map(|c| format!("\"{c}\" REAL")).collect();
            let _ = self.db.execute_batch(&format!(
                "CREATE TABLE ind(market INTEGER NOT NULL, tf INTEGER NOT NULL, t INTEGER NOT NULL, warm INTEGER, {}, PRIMARY KEY(market, tf, t)) WITHOUT ROWID",
                cols.join(", ")
            ));
            for c in ["market", "tf", "t", "warm"] {
                self.ind_have.insert(c.into());
            }
            for c in columns {
                self.ind_have.insert(c.clone());
            }
            return;
        }
        for c in columns {
            if !self.ind_have.contains(c) {
                let _ = self.db.execute_batch(&format!("ALTER TABLE ind ADD COLUMN \"{c}\" REAL"));
                self.ind_have.insert(c.clone());
            }
        }
    }
    // false: dropped (computed from bars changed since)
    fn add_indicators(&mut self, symbol: &str, tf: i32, columns: &[String], rows: &[IndRow], version: &str, replace: bool, gen: i32) -> bool {
        let Some(id) = self.find_id(symbol) else { return false };
        if !self.wanted(id, tf) {
            return false;
        }
        if gen >= 0 && gen < self.gen.get(symbol).copied().unwrap_or(0) {
            return false; // computed before a cancel, a later first day, …
        }
        let bars = self.state(id, tf);
        if bars.count == 0 {
            return false;
        }
        self.ind_table(columns);
        let _ = self.db.execute_batch("BEGIN");
        if replace {
            let _ = self.db.execute("DELETE FROM ind_sync WHERE market = ? AND tf = ?", params![id, tf]);
            let _ = self.db.execute("DELETE FROM ind WHERE market = ? AND tf = ? AND t < ?", params![id, tf, bars.first]);
        }
        let prev_last: i64 = self.db.query_row("SELECT last FROM ind_sync WHERE market = ? AND tf = ?", params![id, tf], |r| r.get(0)).optional().ok().flatten().unwrap_or(0);
        let names: Vec<String> = columns.iter().map(|c| format!("\"{c}\"")).collect();
        let marks: Vec<&str> = columns.iter().map(|_| "?").collect();
        let sql = format!("INSERT OR REPLACE INTO ind(market, tf, t, warm, {}) VALUES(?, ?, ?, ?, {})", names.join(", "), marks.join(", "));
        let (mut last, mut added) = (0i64, 0i64);
        {
            let mut exists = self.db.prepare_cached("SELECT 1 FROM ind WHERE market = ? AND tf = ? AND t = ?").unwrap();
            let mut q = self.db.prepare(&sql).unwrap();
            for r in rows {
                // after the last computed bar: new; before it (a hole filled): new only if not there yet
                let mut is_new = r.t > prev_last || replace;
                if !is_new {
                    is_new = exists.query_row(params![id, tf, r.t], |_| Ok(())).optional().ok().flatten().is_none();
                }
                added += is_new as i64;
                let mut vals: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(id), Box::new(tf), Box::new(r.t), Box::new(r.warm as i32)];
                for i in 0..columns.len() {
                    vals.push(Box::new(opt(r.v.get(i).copied().unwrap_or(f64::NAN))));
                }
                let _ = q.execute(rusqlite::params_from_iter(vals.iter().map(|b| b.as_ref())));
                last = last.max(r.t);
            }
        }
        let _ = self.db.execute(
            "INSERT INTO ind_sync(market, tf, last, count, version) VALUES(?, ?, ?, ?, ?) ON CONFLICT(market, tf) DO UPDATE SET \
             last = MAX(ind_sync.last, excluded.last), count = ind_sync.count + excluded.count, version = excluded.version",
            params![id, tf, last.max(prev_last), added, version],
        );
        let _ = self.db.execute_batch("COMMIT");
        true
    }

    // ---- footprint history
    fn delete_footprint(&mut self, id: i64, venue: &str, before: i64) {
        for t in ["fp_days", "fp_missing"] {
            let _ = self.db.execute(&format!("DELETE FROM {t} WHERE market = ? AND venue = ? AND day < ?"), params![id, venue, before]);
        }
    }
    fn wants_footprint(&self, id: i64, venue: &str, day: i64) -> bool {
        self.pairs.get(&id).map(|p| p.fp.contains(venue) && day >= p.fp_start && !p.paused && !self.all_paused).unwrap_or(false)
    }
    fn add_footprint_day(&mut self, symbol: &str, venue: &str, d: &FpDay, data: &[u8]) -> bool {
        let Some(id) = self.find_id(symbol) else { return false };
        if !self.wants_footprint(id, venue, d.day) {
            return false;
        }
        let _ = self.db.execute_batch("BEGIN");
        let ok = self
            .db
            .execute(
                "INSERT OR REPLACE INTO fp_days(market, venue, day, minutes, trades, levels, bytes, zip_bytes, built, data) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![id, venue, d.day, d.minutes, d.trades, d.levels, data.len() as i64, d.zip_bytes, d.built, data],
            )
            .is_ok();
        let _ = self.db.execute("DELETE FROM fp_missing WHERE market = ? AND venue = ? AND day = ?", params![id, venue, d.day]);
        let _ = self.db.execute_batch("COMMIT");
        ok
    }
    fn footprint_missing(&mut self, symbol: &str, venue: &str, day: i64, why: &str) {
        let Some(id) = self.find_id(symbol) else { return };
        if !self.wants_footprint(id, venue, day) {
            return;
        }
        let _ = self.db.execute(
            "INSERT OR REPLACE INTO fp_missing(market, venue, day, why, checked) VALUES(?, ?, ?, ?, ?)",
            params![id, venue, day, why, chrono::Utc::now().timestamp_millis()],
        );
    }

    // ---- the perpetual's depth and open interest
    fn delete_archive(&mut self, id: i64, kind: &str) {
        let tables: &[&str] = if kind == "depth" { &["depth_days"] } else { &["oi", "oi_days"] };
        for t in tables {
            let _ = self.db.execute(&format!("DELETE FROM {t} WHERE market = ?"), [id]);
        }
        let _ = self.db.execute("DELETE FROM arch_missing WHERE market = ? AND kind = ?", params![id, kind]);
    }
    fn wants_archive(&self, id: i64, kind: &str) -> bool {
        self.pairs.get(&id).map(|p| (if kind == "depth" { p.depth } else { p.oi }) && !p.paused && !self.all_paused).unwrap_or(false)
    }
    fn add_depth_day(&mut self, symbol: &str, d: &ArchDay, data: &[u8]) -> bool {
        let Some(id) = self.find_id(symbol) else { return false };
        if !self.wants_archive(id, "depth") {
            return false;
        }
        let _ = self.db.execute_batch("BEGIN");
        let ok = self
            .db
            .execute(
                "INSERT OR REPLACE INTO depth_days(market, day, samples, bytes, zip_bytes, built, data) VALUES(?, ?, ?, ?, ?, ?, ?)",
                params![id, d.day, d.rows, data.len() as i64, d.zip_bytes, d.built, data],
            )
            .is_ok();
        let _ = self.db.execute("DELETE FROM arch_missing WHERE market = ? AND kind = ? AND day = ?", params![id, "depth", d.day]);
        let _ = self.db.execute_batch("COMMIT");
        ok
    }
    fn add_oi_day(&mut self, symbol: &str, d: &ArchDay, rows: &[OiRow]) -> bool {
        let Some(id) = self.find_id(symbol) else { return false };
        if !self.wants_archive(id, "oi") {
            return false;
        }
        let _ = self.db.execute_batch("BEGIN");
        {
            let mut q = self.db.prepare_cached("INSERT OR REPLACE INTO oi(market, t, oi, oi_value, top_acc, top_pos, accounts, taker) VALUES(?, ?, ?, ?, ?, ?, ?, ?)").unwrap();
            for r in rows {
                let _ = q.execute(params![id, r.t, opt(r.oi), opt(r.oi_value), opt(r.top_accounts), opt(r.top_positions), opt(r.accounts), opt(r.taker_ratio)]);
            }
        }
        let ok = self
            .db
            .execute("INSERT OR REPLACE INTO oi_days(market, day, rows, zip_bytes, built) VALUES(?, ?, ?, ?, ?)", params![id, d.day, rows.len() as i32, d.zip_bytes, d.built])
            .is_ok();
        let _ = self.db.execute("DELETE FROM arch_missing WHERE market = ? AND kind = ? AND day = ?", params![id, "oi", d.day]);
        let _ = self.db.execute_batch("COMMIT");
        ok
    }
    fn archive_missing(&mut self, symbol: &str, kind: &str, day: i64, why: &str) {
        let Some(id) = self.find_id(symbol) else { return };
        if !self.wants_archive(id, kind) {
            return;
        }
        let _ = self.db.execute(
            "INSERT OR REPLACE INTO arch_missing(market, kind, day, why, checked) VALUES(?, ?, ?, ?, ?)",
            params![id, kind, day, why, chrono::Utc::now().timestamp_millis()],
        );
    }
    fn gap_checked(&mut self, symbol: &str, tf: i32, from: i64) {
        let Some(id) = self.find_id(symbol) else { return };
        if self.all_paused || self.pairs.get(&id).map(|p| p.paused).unwrap_or(false) {
            return; // its page was dropped: the hole is not the exchange's
        }
        let _ = self.db.execute("UPDATE gaps SET checked = 1 WHERE market = ? AND tf = ? AND from_t = ?", params![id, tf, from]);
    }
}

fn read_state(db: &Connection, id: i64, tf: i32) -> SyncState {
    db.query_row(
        "SELECT first, last, count, history_done, updated, start_req FROM sync WHERE market = ? AND tf = ?",
        params![id, tf],
        |r| {
            Ok(SyncState {
                first: r.get::<_, Option<i64>>(0)?.unwrap_or(0),
                last: r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                count: r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                history_done: r.get::<_, Option<i32>>(3)?.unwrap_or(0) != 0,
                updated: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                start_req: r.get::<_, Option<i64>>(5)?.unwrap_or(0),
            })
        },
    )
    .optional()
    .ok()
    .flatten()
    .unwrap_or_default()
}

// ------------------------------------------------------------------------------------------------ store
type Job = Box<dyn FnOnce(&mut Writer) + Send>;

#[derive(Default)]
struct PauseState {
    paused: HashSet<String>,
    cancelled: HashSet<String>,
    busy: HashMap<String, i32>,
    gen: HashMap<String, i32>,
    all_paused: bool,
}

pub struct Store {
    path: PathBuf,
    tx: Mutex<mpsc::Sender<Job>>,
    pause: Mutex<PauseState>,
    backfill: Mutex<HashSet<String>>,
    events: broadcast::Sender<StoreEvent>,
    revs: Mutex<HashMap<String, u64>>,
}

/// A write queued at once (in order); await it for its result.
pub struct Pending<R>(tokio::sync::oneshot::Receiver<R>);
impl<R> Future for Pending<R> {
    type Output = R;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<R> {
        match Pin::new(&mut self.0).poll(cx) {
            Poll::Ready(Ok(r)) => Poll::Ready(r),
            Poll::Ready(Err(_)) => Poll::Pending,
            Poll::Pending => Poll::Pending,
        }
    }
}

static STORE: OnceLock<&'static Store> = OnceLock::new();

/// The app's store when it has been opened (quit: nothing to wait for otherwise).
pub fn opened() -> Option<&'static Store> {
    STORE.get().copied()
}

/// <data>/technical-data/technical-data.sqlite
pub fn store() -> &'static Store {
    STORE.get_or_init(|| {
        let path = dw_core::paths::data("technical-data").join("technical-data.sqlite");
        // its earlier names, 2026-11-18: Facts › Markets (facts/market.sqlite), then Charts Data (charts-data/charts-data.sqlite)
        dw_core::paths::move_database(&dw_core::paths::data("").join("charts-data").join("charts-data.sqlite"), &path);
        dw_core::paths::move_database(&dw_core::paths::data("").join("facts").join("market.sqlite"), &path);
        Store::open(path)
    })
}

thread_local! {
    static READERS: RefCell<HashMap<PathBuf, Connection>> = RefCell::new(HashMap::new());
}

impl Store {
    /// Opens (creating) the database at `path` (tests: another file); the store lives as long as the program.
    pub fn open(path: PathBuf) -> &'static Store {
        let (tx, rx) = mpsc::channel::<Job>();
        let (ready_tx, ready_rx) = mpsc::channel::<(Vec<String>, Vec<String>, bool)>();
        let p = path.clone();
        std::thread::Builder::new()
            .name("technicaldata-writer".into())
            .spawn(move || {
                let mut w = Writer::open(&p);
                let _ = ready_tx.send((w.flagged("paused"), w.flagged("cancelled"), w.all_paused));
                while let Ok(job) = rx.recv() {
                    job(&mut w);
                }
            })
            .expect("technicaldata writer");
        let (paused, cancelled, all) = ready_rx.recv().unwrap_or_default();
        let (events, _) = broadcast::channel(4096);
        Box::leak(Box::new(Store {
            path,
            tx: Mutex::new(tx),
            pause: Mutex::new(PauseState { paused: paused.into_iter().collect(), cancelled: cancelled.into_iter().collect(), all_paused: all, ..Default::default() }),
            backfill: Mutex::new(HashSet::new()),
            events,
            revs: Mutex::new(HashMap::new()),
        }))
    }
    pub fn path(&self) -> &PathBuf {
        &self.path
    }
    pub fn subscribe(&self) -> broadcast::Receiver<StoreEvent> {
        self.events.subscribe()
    }
    fn emit(&self, e: StoreEvent) {
        match &e {
            StoreEvent::Changed { market, tf, .. } | StoreEvent::IndicatorsChanged { market, tf } => {
                *self.revs.lock().entry(format!("{market}|{tf}")).or_insert(0) += 1;
                notify_ui("bars", market, *tf);
            }
            StoreEvent::PairsChanged(m) => dw_core::events::emit("technicaldata", serde_json::json!({ "kind": "pairs", "market": m })),
            StoreEvent::PausedChanged(m) => dw_core::events::emit("technicaldata", serde_json::json!({ "kind": "paused", "market": m })),
            StoreEvent::FootprintChanged { market, .. } | StoreEvent::ArchiveChanged { market, .. } => {
                *self.revs.lock().entry(format!("{market}|archive")).or_insert(0) += 1;
                notify_ui("archive", market, 0);
            }
            _ => {}
        }
        let _ = self.events.send(e);
    }
    /// grows with every change of the bars / indicators of a series ("<market>|<tf>") or a pair's archives ("|archive")
    pub fn rev(&self, key: &str) -> u64 {
        self.revs.lock().get(key).copied().unwrap_or(0)
    }
    fn queue<R: Send + 'static>(&self, f: impl FnOnce(&mut Writer) -> R + Send + 'static) -> Pending<R> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let _ = self.tx.lock().send(Box::new(move |w| {
            let _ = tx.send(f(w));
        }));
        Pending(rx)
    }
    /// The writes queued so far are done (async).
    pub async fn wait(&self) {
        self.queue(|_| ()).await
    }
    /// The same, from a blocking thread.
    pub fn wait_blocking(&self) {
        let (tx, rx) = mpsc::channel();
        let _ = self.tx.lock().send(Box::new(move |_| {
            let _ = tx.send(());
        }));
        let _ = rx.recv();
    }

    // ---- writes, in order
    pub fn add(&'static self, market: &str, tf: i32, rows: Vec<Kline>) -> Pending<i32> {
        let m = market.to_string();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let _ = self.tx.lock().send(Box::new(move |w| {
            let (added, from) = w.add(&m, tf, &rows);
            if added > 0 {
                self.emit(StoreEvent::Changed { market: m.clone(), tf, from });
            }
            let _ = tx.send(added);
        }));
        Pending(rx)
    }
    pub fn set_history_done(&self, market: &str, tf: i32) -> Pending<()> {
        let m = market.to_string();
        self.queue(move |w| w.history_done(&m, tf))
    }
    /// finds the holes of a series and records them
    pub fn scan_gaps(&self, market: &str, tf: i32) -> Pending<Vec<Gap>> {
        let m = market.to_string();
        self.queue(move |w| w.scan_gaps(&m, tf))
    }
    pub fn set_gap_checked(&self, market: &str, tf: i32, from: i64) -> Pending<()> {
        let m = market.to_string();
        self.queue(move |w| w.gap_checked(&m, tf, from))
    }
    pub fn set_pair_spec(&'static self, market: &str, spec: Value) -> Pending<()> {
        let gen = self.begin_change(market);
        let m = market.to_string();
        self.queue(move |w| {
            w.set_gen(&m, gen);
            w.set_pair(&m, &spec);
            self.end_change(&m);
            self.emit(StoreEvent::PairsChanged(m.clone()));
        })
    }
    pub fn remove_pair(&'static self, market: &str) -> Pending<()> {
        let gen = self.begin_change(market);
        let m = market.to_string();
        self.queue(move |w| {
            w.set_gen(&m, gen);
            w.remove_pair(&m);
            {
                let mut p = self.pause.lock();
                p.paused.remove(&m);
                p.cancelled.remove(&m);
            }
            self.end_change(&m);
            self.emit(StoreEvent::PairsChanged(m.clone()));
        })
    }
    pub fn cancel_pair(&'static self, market: &str) -> Pending<()> {
        {
            let mut p = self.pause.lock();
            p.paused.insert(market.to_string()); // at once: nothing more is written for it
            p.cancelled.insert(market.to_string());
        }
        let gen = self.begin_change(market); // and nothing started again before the delete is written
        let m = market.to_string();
        self.queue(move |w| {
            w.set_gen(&m, gen);
            w.cancel_pair(&m);
            self.end_change(&m);
            self.emit(StoreEvent::PairsChanged(m.clone()));
        })
    }
    pub fn set_paused(&'static self, market: &str, paused: bool) {
        {
            let mut p = self.pause.lock();
            if paused {
                p.paused.insert(market.to_string());
            } else {
                p.paused.remove(market);
                p.cancelled.remove(market);
            }
        }
        let m = market.to_string();
        let _ = self.queue(move |w| w.set_paused_flag(&m, paused, false));
        self.emit(StoreEvent::PausedChanged(market.to_string()));
    }
    pub fn set_all_paused(&'static self, paused: bool) {
        self.pause.lock().all_paused = paused;
        let _ = self.queue(move |w| w.set_all_paused_flag(paused));
        self.emit(StoreEvent::PausedChanged(String::new()));
    }
    pub fn set_start_requested(&self, market: &str, tf: i32, start: i64) -> Pending<()> {
        let m = market.to_string();
        self.queue(move |w| w.start_requested(&m, tf, start))
    }
    /// A collector fetching the bars before the first stored one marks the series while it does: the indicators wait
    /// and compute once from the earliest bar added, when BackfillDone comes.
    pub fn set_backfilling(&self, market: &str, tf: i32, on: bool) {
        let k = format!("{market}|{tf}");
        if on {
            self.backfill.lock().insert(k);
            return;
        }
        if self.backfill.lock().remove(&k) {
            self.emit(StoreEvent::BackfillDone { market: market.to_string(), tf });
        }
    }
    pub fn backfilling(&self, market: &str, tf: i32) -> bool {
        self.backfill.lock().contains(&format!("{market}|{tf}"))
    }
    pub fn set_meta(&self, key: &str, value: &str) -> Pending<()> {
        let (k, v) = (key.to_string(), value.to_string());
        self.queue(move |w| w.put_meta(&k, &v))
    }
    pub fn clear_indicators(&'static self, market: &str, tf: i32) -> Pending<()> {
        let m = market.to_string();
        self.queue(move |w| {
            w.clear_indicators(&m, tf);
            self.emit(StoreEvent::IndicatorsChanged { market: m.clone(), tf });
        })
    }
    /// indicators: columns = the value names, in IndRow::v order; replace = drop that series' rows first; generation:
    /// generation(market) when the computation started (-1: no check); older than a change since → dropped
    #[allow(clippy::too_many_arguments)]
    pub fn add_indicators(&'static self, market: &str, tf: i32, columns: Vec<String>, rows: Vec<IndRow>, version: String, replace: bool, generation: i32) -> Pending<bool> {
        let m = market.to_string();
        self.queue(move |w| {
            let written = w.add_indicators(&m, tf, &columns, &rows, &version, replace, generation);
            if written {
                self.emit(StoreEvent::IndicatorsChanged { market: m.clone(), tf });
            }
            written
        })
    }
    pub fn add_footprint_day(&'static self, market: &str, venue: &str, info: FpDay, data: Vec<u8>) -> Pending<bool> {
        let (m, v) = (market.to_string(), venue.to_string());
        self.queue(move |w| {
            let ok = w.add_footprint_day(&m, &v, &info, &data);
            if ok {
                self.emit(StoreEvent::FootprintChanged { market: m.clone(), venue: v.clone(), day: info.day });
            }
            ok
        })
    }
    pub fn set_footprint_missing(&self, market: &str, venue: &str, day: i64, why: &str) -> Pending<()> {
        let (m, v, y) = (market.to_string(), venue.to_string(), why.to_string());
        self.queue(move |w| w.footprint_missing(&m, &v, day, &y))
    }
    pub fn add_depth_day(&'static self, market: &str, info: ArchDay, data: Vec<u8>) -> Pending<bool> {
        let m = market.to_string();
        self.queue(move |w| {
            let ok = w.add_depth_day(&m, &info, &data);
            if ok {
                self.emit(StoreEvent::ArchiveChanged { market: m.clone(), kind: "depth".into(), day: info.day });
            }
            ok
        })
    }
    pub fn add_oi_day(&'static self, market: &str, info: ArchDay, rows: Vec<OiRow>) -> Pending<bool> {
        let m = market.to_string();
        self.queue(move |w| {
            let ok = w.add_oi_day(&m, &info, &rows);
            if ok {
                self.emit(StoreEvent::ArchiveChanged { market: m.clone(), kind: "oi".into(), day: info.day });
            }
            ok
        })
    }
    pub fn set_archive_missing(&self, market: &str, kind: &str, day: i64, why: &str) -> Pending<()> {
        let (m, k, y) = (market.to_string(), kind.to_string(), why.to_string());
        self.queue(move |w| w.archive_missing(&m, &k, day, &y))
    }

    // ---- pause (known here at once, before the write)
    /// the pair, or everything, or a change of it still being written
    pub fn is_paused(&self, market: &str) -> bool {
        let p = self.pause.lock();
        p.all_paused || p.paused.contains(market) || p.busy.get(market).copied().unwrap_or(0) > 0
    }
    pub fn pair_paused(&self, market: &str) -> bool {
        self.pause.lock().paused.contains(market)
    }
    pub fn all_paused(&self) -> bool {
        self.pause.lock().all_paused
    }
    pub fn cancelled(&self, market: &str) -> bool {
        self.pause.lock().cancelled.contains(market)
    }
    pub fn busy(&self, market: &str) -> bool {
        self.pause.lock().busy.get(market).copied().unwrap_or(0) > 0
    }
    pub fn generation(&self, market: &str) -> i32 {
        self.pause.lock().gen.get(market).copied().unwrap_or(0)
    }
    fn begin_change(&self, market: &str) -> i32 {
        let gen = {
            let mut p = self.pause.lock();
            *p.busy.entry(market.to_string()).or_insert(0) += 1;
            let g = p.gen.entry(market.to_string()).or_insert(0);
            *g += 1;
            *g
        };
        self.emit(StoreEvent::PausedChanged(market.to_string())); // the collectors let go of it now
        gen
    }
    fn end_change(&self, market: &str) {
        let mut p = self.pause.lock();
        let n = p.busy.entry(market.to_string()).or_insert(0);
        *n -= 1;
        if *n <= 0 {
            p.busy.remove(market);
        }
    }

    // ---- reads (one connection per thread)
    fn with_db<R>(&self, f: impl FnOnce(&Connection) -> R) -> Option<R> {
        READERS.with(|r| {
            let mut m = r.borrow_mut();
            if !m.contains_key(&self.path) {
                let c = Connection::open(&self.path).ok()?;
                let _ = c.busy_timeout(std::time::Duration::from_secs(5));
                m.insert(self.path.clone(), c);
            }
            Some(f(m.get(&self.path).unwrap()))
        })
    }
    fn id_of(db: &Connection, symbol: &str) -> Option<i64> {
        db.query_row("SELECT id FROM markets WHERE symbol = ?", [symbol], |r| r.get(0)).optional().ok().flatten()
    }
    pub fn state(&self, market: &str, tf: i32) -> SyncState {
        self.with_db(|db| Self::id_of(db, market).map(|id| read_state(db, id, tf)).unwrap_or_default()).unwrap_or_default()
    }
    fn klines(&self, sql: &str, market: &str, p: impl Fn(i64) -> Vec<Box<dyn rusqlite::ToSql>>) -> Vec<Kline> {
        self.with_db(|db| {
            let Some(id) = Self::id_of(db, market) else { return vec![] };
            let Ok(mut q) = db.prepare(sql) else { return vec![] };
            let args = p(id);
            let v: Vec<Kline> = q.query_map(rusqlite::params_from_iter(args.iter().map(|b| b.as_ref())), kline_of).map(|it| it.flatten().collect()).unwrap_or_default();
            v
        })
        .unwrap_or_default()
    }
    /// t in [from, to]
    pub fn range(&self, market: &str, tf: i32, from: i64, to: i64, limit: i64) -> Vec<Kline> {
        let lim = if limit > 0 { format!(" LIMIT {limit}") } else { String::new() };
        self.klines(&format!("SELECT {COLS} FROM bars WHERE market = ? AND tf = ? AND t >= ? AND t <= ? ORDER BY t{lim}"), market, |id| {
            vec![Box::new(id), Box::new(tf), Box::new(from), Box::new(to)]
        })
    }
    /// the n newest, oldest first
    pub fn last(&self, market: &str, tf: i32, n: i64) -> Vec<Kline> {
        if n <= 0 {
            return vec![];
        }
        let mut v = self.klines(&format!("SELECT {COLS} FROM bars WHERE market = ? AND tf = ? ORDER BY t DESC LIMIT ?"), market, |id| {
            vec![Box::new(id), Box::new(tf), Box::new(n)]
        });
        v.reverse();
        v
    }
    /// bars with t in [from, to]
    pub fn count(&self, market: &str, tf: i32, from: i64, to: i64) -> i64 {
        self.with_db(|db| {
            let Some(id) = Self::id_of(db, market) else { return 0 };
            db.query_row("SELECT COUNT(*) FROM bars WHERE market = ? AND tf = ? AND t >= ? AND t <= ?", params![id, tf, from, to], |r| r.get(0)).unwrap_or(0)
        })
        .unwrap_or(0)
    }
    /// the n bars before t, oldest first
    pub fn before(&self, market: &str, tf: i32, t: i64, n: i64) -> Vec<Kline> {
        if n <= 0 {
            return vec![];
        }
        let mut v = self.klines(&format!("SELECT {COLS} FROM bars WHERE market = ? AND tf = ? AND t < ? ORDER BY t DESC LIMIT ?"), market, |id| {
            vec![Box::new(id), Box::new(tf), Box::new(t), Box::new(n)]
        });
        v.reverse();
        v
    }
    pub fn gaps(&self, market: &str, tf: i32) -> Vec<Gap> {
        self.with_db(|db| {
            let Some(id) = Self::id_of(db, market) else { return vec![] };
            let Ok(mut q) = db.prepare("SELECT from_t, to_t, missing, checked FROM gaps WHERE market = ? AND tf = ? ORDER BY from_t") else { return vec![] };
            let v: Vec<Gap> = q
                .query_map(params![id, tf], |r| {
                    Ok(Gap {
                        from: r.get(0)?,
                        to: r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                        missing: r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                        checked: r.get::<_, Option<i32>>(3)?.unwrap_or(0) != 0,
                    })
                })
                .map(|it| it.flatten().collect())
                .unwrap_or_default();
            v
        })
        .unwrap_or_default()
    }
    /// every market with a row (the pairs, in the order added)
    pub fn markets(&self) -> Vec<String> {
        self.with_db(|db| {
            db.prepare("SELECT symbol FROM markets ORDER BY id").and_then(|mut q| q.query_map([], |r| r.get::<_, String>(0)).map(|it| it.flatten().collect())).unwrap_or_default()
        })
        .unwrap_or_default()
    }
    pub fn meta(&self, key: &str) -> String {
        self.with_db(|db| db.query_row("SELECT v FROM meta WHERE k = ?", [key], |r| r.get::<_, Option<String>>(0)).optional().ok().flatten().flatten().unwrap_or_default())
            .unwrap_or_default()
    }
    /// the pairs recorded, in the order added
    pub fn pairs(&self) -> Vec<String> {
        self.with_db(|db| {
            db.prepare("SELECT m.symbol FROM pairs p JOIN markets m ON m.id = p.market ORDER BY p.added, p.market")
                .and_then(|mut q| q.query_map([], |r| r.get::<_, String>(0)).map(|it| it.flatten().collect()))
                .unwrap_or_default()
        })
        .unwrap_or_default()
    }
    /// empty object when not a pair
    pub fn pair_spec(&self, market: &str) -> Value {
        self.with_db(|db| {
            let Some(id) = Self::id_of(db, market) else { return Value::Object(Default::default()) };
            db.query_row("SELECT spec FROM pairs WHERE market = ?", [id], |r| r.get::<_, String>(0))
                .optional()
                .ok()
                .flatten()
                .map(|s| parse_spec(&s))
                .unwrap_or(Value::Object(Default::default()))
        })
        .unwrap_or(Value::Object(Default::default()))
    }
    pub fn is_pair(&self, market: &str) -> bool {
        self.pair_spec(market).as_object().map(|o| !o.is_empty()).unwrap_or(false)
    }
    /// the pair's own value columns, in IndRow::v order
    pub fn indicator_columns_of(&self, market: &str) -> Vec<String> {
        column_names(&spec_from_json(&self.pair_spec(market)))
    }
    pub fn ind_state(&self, market: &str, tf: i32) -> IndState {
        self.with_db(|db| {
            let Some(id) = Self::id_of(db, market) else { return IndState::default() };
            db.query_row("SELECT last, count, version FROM ind_sync WHERE market = ? AND tf = ?", params![id, tf], |r| {
                Ok(IndState {
                    last: r.get::<_, Option<i64>>(0)?.unwrap_or(0),
                    count: r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                    version: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                })
            })
            .optional()
            .ok()
            .flatten()
            .unwrap_or_default()
        })
        .unwrap_or_default()
    }
    /// the value columns of the table, in order (empty before any)
    pub fn indicator_columns(&self) -> Vec<String> {
        self.with_db(|db| {
            let v: Vec<String> = db.prepare("PRAGMA table_info(ind)").and_then(|mut q| q.query_map([], |r| r.get::<_, String>(1)).map(|it| it.flatten().collect())).unwrap_or_default();
            v.into_iter().skip(4).collect()
        })
        .unwrap_or_default()
    }
    /// the pair's columns (IndRow::v in indicator_columns_of(market) order; NaN where none)
    pub fn indicators(&self, market: &str, tf: i32, from: i64, to: i64, limit: i64) -> Vec<IndRow> {
        let cols = self.indicator_columns_of(market);
        let have = self.indicator_columns();
        if cols.is_empty() || have.is_empty() {
            return vec![];
        }
        let names: Vec<String> = cols.iter().map(|c| if have.contains(c) { format!("\"{c}\"") } else { "NULL".into() }).collect();
        let lim = if limit > 0 { format!(" LIMIT {limit}") } else { String::new() };
        let sql = format!("SELECT t, warm, {} FROM ind WHERE market = ? AND tf = ? AND t >= ? AND t <= ? ORDER BY t{lim}", names.join(", "));
        let n = cols.len();
        self.with_db(|db| {
            let Some(id) = Self::id_of(db, market) else { return vec![] };
            let Ok(mut q) = db.prepare(&sql) else { return vec![] };
            let v: Vec<IndRow> = q
                .query_map(params![id, tf, from, to], |r| {
                    let mut v = Vec::with_capacity(n);
                    for i in 0..n {
                        v.push(r.get::<_, Option<f64>>(2 + i)?.unwrap_or(f64::NAN));
                    }
                    Ok(IndRow { t: r.get(0)?, warm: r.get::<_, Option<i32>>(1)?.unwrap_or(0) != 0, v })
                })
                .map(|it| it.flatten().collect())
                .unwrap_or_default();
            v
        })
        .unwrap_or_default()
    }
    /// the database and its WAL
    pub fn file_bytes(&self) -> i64 {
        let a = std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        let b = std::fs::metadata(format!("{}-wal", self.path.display())).map(|m| m.len()).unwrap_or(0);
        (a + b) as i64
    }

    // ---- footprint and the perpetual's archives
    /// ascending day
    pub fn footprint_days(&self, market: &str, venue: &str) -> Vec<FpDay> {
        self.with_db(|db| {
            let Some(id) = Self::id_of(db, market) else { return vec![] };
            let Ok(mut q) = db.prepare("SELECT day, minutes, trades, levels, bytes, zip_bytes, built FROM fp_days WHERE market = ? AND venue = ? ORDER BY day") else { return vec![] };
            let v: Vec<FpDay> = q
                .query_map(params![id, venue], |r| {
                    Ok(FpDay {
                        day: r.get(0)?,
                        minutes: r.get::<_, Option<i32>>(1)?.unwrap_or(0),
                        trades: r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                        levels: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                        bytes: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                        zip_bytes: r.get::<_, Option<i64>>(5)?.unwrap_or(0),
                        built: r.get::<_, Option<i64>>(6)?.unwrap_or(0),
                    })
                })
                .map(|it| it.flatten().collect())
                .unwrap_or_default();
            v
        })
        .unwrap_or_default()
    }
    /// day → why
    pub fn footprint_missing(&self, market: &str, venue: &str) -> HashMap<i64, String> {
        self.with_db(|db| {
            let Some(id) = Self::id_of(db, market) else { return HashMap::new() };
            db.prepare("SELECT day, why FROM fp_missing WHERE market = ? AND venue = ?")
                .and_then(|mut q| q.query_map(params![id, venue], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default()))).map(|it| it.flatten().collect()))
                .unwrap_or_default()
        })
        .unwrap_or_default()
    }
    /// empty if not stored
    pub fn footprint_data(&self, market: &str, venue: &str, day: i64) -> Vec<u8> {
        self.with_db(|db| {
            let Some(id) = Self::id_of(db, market) else { return vec![] };
            db.query_row("SELECT data FROM fp_days WHERE market = ? AND venue = ? AND day = ?", params![id, venue, day], |r| r.get::<_, Option<Vec<u8>>>(0))
                .optional()
                .ok()
                .flatten()
                .flatten()
                .unwrap_or_default()
        })
        .unwrap_or_default()
    }
    /// kind "depth" or "oi"; ascending day
    pub fn archive_days(&self, market: &str, kind: &str) -> Vec<ArchDay> {
        // oi rows have no blob: their size is counted as SQLite keeps them (about 60 bytes a row)
        let sql = if kind == "depth" {
            "SELECT day, samples, bytes, zip_bytes, built FROM depth_days WHERE market = ? ORDER BY day"
        } else {
            "SELECT day, rows, rows * 60, zip_bytes, built FROM oi_days WHERE market = ? ORDER BY day"
        };
        self.with_db(|db| {
            let Some(id) = Self::id_of(db, market) else { return vec![] };
            let Ok(mut q) = db.prepare(sql) else { return vec![] };
            let v: Vec<ArchDay> = q
                .query_map([id], |r| {
                    Ok(ArchDay {
                        day: r.get(0)?,
                        rows: r.get::<_, Option<i32>>(1)?.unwrap_or(0),
                        bytes: r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                        zip_bytes: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                        built: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                    })
                })
                .map(|it| it.flatten().collect())
                .unwrap_or_default();
            v
        })
        .unwrap_or_default()
    }
    pub fn archive_missing(&self, market: &str, kind: &str) -> HashMap<i64, String> {
        self.with_db(|db| {
            let Some(id) = Self::id_of(db, market) else { return HashMap::new() };
            db.prepare("SELECT day, why FROM arch_missing WHERE market = ? AND kind = ?")
                .and_then(|mut q| q.query_map(params![id, kind], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default()))).map(|it| it.flatten().collect()))
                .unwrap_or_default()
        })
        .unwrap_or_default()
    }
    pub fn depth_data(&self, market: &str, day: i64) -> Vec<u8> {
        self.with_db(|db| {
            let Some(id) = Self::id_of(db, market) else { return vec![] };
            db.query_row("SELECT data FROM depth_days WHERE market = ? AND day = ?", params![id, day], |r| r.get::<_, Option<Vec<u8>>>(0))
                .optional()
                .ok()
                .flatten()
                .flatten()
                .unwrap_or_default()
        })
        .unwrap_or_default()
    }
    /// t in [from, to)
    pub fn open_interest(&self, market: &str, from: i64, to: i64) -> Vec<OiRow> {
        self.with_db(|db| {
            let Some(id) = Self::id_of(db, market) else { return vec![] };
            let Ok(mut q) = db.prepare("SELECT t, oi, oi_value, top_acc, top_pos, accounts, taker FROM oi WHERE market = ? AND t >= ? AND t < ? ORDER BY t") else { return vec![] };
            let v: Vec<OiRow> = q
                .query_map(params![id, from, to], |r| {
                    let f = |i: usize| -> rusqlite::Result<f64> { Ok(r.get::<_, Option<f64>>(i)?.unwrap_or(f64::NAN)) };
                    Ok(OiRow { t: r.get(0)?, oi: f(1)?, oi_value: f(2)?, top_accounts: f(3)?, top_positions: f(4)?, accounts: f(5)?, taker_ratio: f(6)? })
                })
                .map(|it| it.flatten().collect())
                .unwrap_or_default();
            v
        })
        .unwrap_or_default()
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    pub fn tmp_store() -> &'static Store {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("dw-technicaldata-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Store::open(dir.join("technical-data.sqlite"))
    }
    pub const T0: i64 = 1502928000; // 2017-08-17 00:00 UTC, BTCUSDT's first day on Binance
    pub const TF: i32 = 60;

    #[tokio::test]
    async fn storing_the_same_bars_twice_keeps_one_copy() {
        let st = tmp_store();
        let rows: Vec<Kline> = (0..10).map(|i| Kline { t: T0 + i * TF as i64, o: 1.0, h: 2.0, l: 0.5, c: 1.5, v: 10.0, qv: 15.0, n: 3, tbv: 4.0, tbqv: 6.0 }).collect();
        let _ = st.add("BINANCE:BTCUSDT", TF, rows.clone());
        let _ = st.add("BINANCE:BTCUSDT", TF, rows[5..].to_vec());
        st.wait().await;
        assert_eq!(st.state("BINANCE:BTCUSDT", TF).count, 10);
        assert_eq!(st.range("BINANCE:BTCUSDT", TF, 0, i64::MAX, -1).len(), 10);
        assert_eq!(st.markets()[0], "BINANCE:BTCUSDT"); // then the seven forex majors
        assert_eq!(st.pairs().len(), 8);
    }

    #[tokio::test]
    async fn pause_kept_when_the_database_is_opened_again() {
        let st = tmp_store();
        st.set_all_paused(true);
        st.set_paused("DUKASCOPY:EURUSD", true);
        st.wait().await;
        let again = Store::open(st.path().clone());
        assert!(again.all_paused());
        assert!(again.pair_paused("DUKASCOPY:EURUSD"));
        assert!(!again.pair_paused("BINANCE:BTCUSDT"));
        // a paused pair writes nothing
        let _ = again.add("DUKASCOPY:EURUSD", 3600, vec![Kline::ohlcv(T0, 1.0, 1.0, 1.0, 1.0, 1.0)]);
        again.wait().await;
        assert_eq!(again.state("DUKASCOPY:EURUSD", 3600).count, 0);
    }
}
