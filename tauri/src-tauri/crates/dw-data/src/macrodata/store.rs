//! Facts: every economic fact Deepwater knows — a value of one indicator at one moment, real or forecast — kept in a
//! SQLite database (<data>/macro-data/macro-data.sqlite, the Qt app's file and schema) and linked into chains.
//! Port of src/macrodata/MacroDataStore.{h,cpp}.
//!
//! Chain: the facts of ONE indicator of ONE kind, from ONE origin, e.g. "ECB policy rate (actual)", "US CPI y/y
//! (ForexFactory consensus)", "EUR/USD daily close", "ING forecast of EUR/USD". A forecast never shares a chain with the
//! actual values it predicts (different kind), it points at them through its target date and the chain's targetChain.
//! Each fact links to the previous fact of its chain (prev), in the order of its period (then target, then recording).
//!
//! Revisions (user's choice): a new value for a period that already has a fact is a NEW fact in the same chain, marked
//! `revises` = the fact it corrects; nothing is overwritten, so what was known at each date stays known (recorded time).
//! Nothing is ever refused (user's rule, 2026-11-16): a value going back to one the period already had is a revision too.
//! A chain holds ONE source: another source's figure for the same period is in that source's chain, never a revision.
//! Chains in "changes" mode (policy rates) keep a fact only when the value differs from the previous one.
//! Facts imported from history carry origin "import"; facts seen as they appear carry "live". No hashes: plain links.
//!
//! Writes go through one worker thread in order (big imports never block anything else); reads use read-only
//! connections of their own (SQLite WAL lets both work at once).
use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Timelike, Utc};
use parking_lot::Mutex;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{mpsc, OnceLock};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ChainDef {
    /// "rate:us", "macro:fr:inflation", "px:EURUSD:close", "fc:ing:EURUSD", "cal:USD|CPI y/y:consensus"
    pub key: String,
    /// rates | macro | calendar | prices | forecasts | positioning
    pub family: String,
    pub subject: String,
    pub indicator: String,
    /// actual | forecast | consensus | implied | price
    pub kind: String,
    pub source: String,
    pub unit: String,
    /// D W M Q A E (event)
    pub freq: String,
    /// levels: one fact per period | changes: a fact only when the value changes
    pub mode: String,
    /// forecasts: the chain of the actual values they predict
    pub target_chain: String,
}
impl ChainDef {
    pub fn new() -> ChainDef {
        ChainDef { mode: "levels".into(), ..Default::default() }
    }
}

/// An observation handed to the store; becomes a fact unless it repeats a known one. Times in ms since epoch, UTC.
#[derive(Clone, Debug)]
pub struct Obs {
    pub chain: String,
    /// start of the period the value describes; for a forecast: when it was made. None: undated (skipped).
    pub period: Option<i64>,
    /// forecasts: the period they predict
    pub target: Option<i64>,
    /// when the value was published / observed, if known
    pub at: Option<i64>,
    pub value: f64,
    pub text: String,
    pub note: String,
}
impl Obs {
    pub fn new(chain: &str) -> Obs {
        Obs { chain: chain.to_string(), period: None, target: None, at: None, value: f64::NAN, text: String::new(), note: String::new() }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fact {
    pub id: i64,
    pub chain: i64,
    pub prev: i64,
    pub revises: i64,
    pub period: i64,
    pub target: i64,
    pub at: i64,
    pub recorded: i64,
    #[serde(serialize_with = "ser_nan")]
    pub value: f64,
    pub text: String,
    pub origin: String,
    pub note: String,
}

pub fn ser_nan<S: serde::Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    if v.is_finite() {
        s.serialize_f64(*v)
    } else {
        s.serialize_none()
    }
}

/// One month of one chain, for the 3D views: the last value of the month (forecasts: the latest forecast for that
/// month) and its rank among all the chain's months, 0 = lowest ever, 1 = highest. Kept in facts_monthly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonthCell {
    /// year * 12 + (month - 1)
    pub month: i32,
    pub value: f32,
    pub rank: f32,
    pub count: i32,
    pub revisions: i32,
}
impl Default for MonthCell {
    fn default() -> Self {
        MonthCell { month: 0, value: f32::NAN, rank: 0.5, count: 0, revisions: 0 }
    }
}
pub fn month_index(d: NaiveDate) -> i32 {
    d.year() * 12 + d.month() as i32 - 1
}
pub fn month_date(m: i32) -> NaiveDate {
    NaiveDate::from_ymd_opt(m.div_euclid(12), (m.rem_euclid(12) + 1) as u32, 1).unwrap_or_default()
}
pub fn from_ms(ms: i64) -> DateTime<Utc> {
    Utc.timestamp_millis_opt(ms).single().unwrap_or_default()
}
pub fn day_ms(d: NaiveDate) -> i64 {
    d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp_millis()
}
fn month_of_ms(ms: i64) -> i32 {
    month_index(from_ms(ms).date_naive())
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chain {
    pub id: i64,
    #[serde(flatten)]
    pub def: ChainDef,
    pub count: i64,
    pub revisions: i64,
    /// period range (ms)
    pub first: i64,
    pub last: i64,
}

fn same(a: f64, b: f64) -> bool {
    if a.is_nan() && b.is_nan() {
        return true;
    }
    if a.is_nan() || b.is_nan() {
        return false;
    }
    (a - b).abs() <= 1e-9 * 1f64.max(b.abs())
}
fn opt_f(v: Option<f64>) -> f64 {
    v.unwrap_or(f64::NAN)
}
fn val(v: f64) -> Option<f64> {
    if v.is_nan() {
        None
    } else {
        Some(v)
    }
}

const SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS chains(id INTEGER PRIMARY KEY, key TEXT UNIQUE NOT NULL, family TEXT, subject TEXT, \
     indicator TEXT, kind TEXT, source TEXT, unit TEXT, freq TEXT, mode TEXT, target_chain TEXT, created INTEGER)",
    "CREATE TABLE IF NOT EXISTS facts(id INTEGER PRIMARY KEY, chain INTEGER NOT NULL, prev INTEGER, revises INTEGER, \
     period INTEGER NOT NULL, target INTEGER NOT NULL DEFAULT 0, at INTEGER, recorded INTEGER NOT NULL, value REAL, \
     text TEXT, origin TEXT, note TEXT)",
    "CREATE INDEX IF NOT EXISTS facts_slot ON facts(chain, period, target, recorded)",
    "CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v TEXT)",
    // per-chain totals kept by the writer, so the tab never aggregates millions of rows
    "CREATE TABLE IF NOT EXISTS chain_stats(chain INTEGER PRIMARY KEY, count INTEGER, revisions INTEGER, first INTEGER, last INTEGER)",
    // one row per chain and month, for the 3D views (see MonthCell)
    "CREATE TABLE IF NOT EXISTS facts_monthly(chain INTEGER NOT NULL, month INTEGER NOT NULL, value REAL, rank REAL, n INTEGER, \
     rev INTEGER, PRIMARY KEY(chain, month)) WITHOUT ROWID",
];

// ------------------------------------------------------------------------------------------------ writer
pub struct Writer {
    db: Option<Connection>,
    pub stop: &'static AtomicBool,
}

type Job = Box<dyn FnOnce(&mut Writer) + Send>;

impl Writer {
    fn open(path: &PathBuf, stop: &'static AtomicBool) -> Writer {
        let db = match Connection::open(path) {
            Ok(c) => c,
            Err(e) => {
                log::warn!("[macro-data] cannot open {}: {e}", path.display());
                return Writer { db: None, stop };
            }
        };
        let _ = db.pragma_update(None, "journal_mode", "WAL");
        let _ = db.pragma_update(None, "synchronous", "NORMAL");
        let _ = db.busy_timeout(std::time::Duration::from_secs(5));
        for s in SCHEMA {
            if let Err(e) = db.execute_batch(s) {
                log::warn!("[macro-data] {s}: {e}");
            }
        }
        // databases written before chain_stats existed: fill it once
        let n: i64 = db.query_row("SELECT COUNT(*) FROM chain_stats", [], |r| r.get(0)).unwrap_or(0);
        if n == 0 {
            let _ = db.execute_batch(
                "INSERT INTO chain_stats(chain, count, revisions, first, last) SELECT chain, COUNT(*), SUM(revises IS NOT NULL), \
                 MIN(period), MAX(period) FROM facts GROUP BY chain",
            );
        }
        Writer { db: Some(db), stop }
    }
    fn db(&self) -> &Connection {
        self.db.as_ref().expect("macro-data database")
    }
    pub fn set_meta(&mut self, k: &str, v: &str) {
        if self.db.is_none() {
            return;
        }
        let _ = self.db().execute("INSERT INTO meta(k, v) VALUES(?, ?) ON CONFLICT(k) DO UPDATE SET v = excluded.v", params![k, v]);
    }

    /// {added, revised, keys of the chains that changed}
    pub fn write(&mut self, defs: &[ChainDef], obs: &[Obs]) -> (i32, i32, Vec<String>) {
        let (mut added, mut revised) = (0, 0);
        let mut touched = vec![];
        if self.db.is_none() {
            return (0, 0, vec![]);
        }
        let now = Utc::now().timestamp_millis();
        let _ = self.db().execute_batch("BEGIN");
        for d in defs {
            let r = self.db().execute(
                "INSERT INTO chains(key, family, subject, indicator, kind, source, unit, freq, mode, target_chain, created) \
                 VALUES(?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(key) DO UPDATE SET family=excluded.family, subject=excluded.subject, \
                 indicator=excluded.indicator, kind=excluded.kind, source=excluded.source, unit=excluded.unit, freq=excluded.freq, \
                 mode=excluded.mode, target_chain=excluded.target_chain",
                params![d.key, d.family, d.subject, d.indicator, d.kind, d.source, d.unit, d.freq, d.mode, d.target_chain, now],
            );
            if let Err(e) = r {
                log::warn!("[macro-data] chain {}: {e}", d.key);
            }
        }
        // the observations by chain, in the order chains first appear
        let mut order: Vec<&str> = vec![];
        let mut by_chain: HashMap<&str, Vec<&Obs>> = HashMap::new();
        for o in obs {
            let e = by_chain.entry(o.chain.as_str()).or_insert_with(|| {
                order.push(o.chain.as_str());
                vec![]
            });
            e.push(o);
        }
        for key in order {
            let mut list = by_chain.remove(key).unwrap_or_default();
            let row: Option<(i64, String)> = self
                .db()
                .query_row("SELECT id, mode FROM chains WHERE key = ?", [key], |r| Ok((r.get(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default())))
                .optional()
                .ok()
                .flatten();
            let Some((chain_id, mode)) = row else { continue };
            let changes_mode = mode == "changes";
            let origin = if self.live(chain_id) { "live" } else { "import" };
            list.sort_by(|a, b| a.period.unwrap_or(i64::MIN).cmp(&b.period.unwrap_or(i64::MIN)));
            // only the slots this batch can touch are read: from its first period on, plus (changes mode) the chain's
            // latest value before it
            let Some(min_p) = list.iter().filter_map(|o| o.period).min() else { continue };
            let mut known: HashMap<(i64, i64), (i64, f64, String)> = HashMap::new();
            let mut by_period: BTreeMap<i64, f64> = BTreeMap::new();
            {
                let mut q = self
                    .db()
                    .prepare_cached("SELECT id, period, target, value, text FROM facts WHERE chain = ? AND period >= ? ORDER BY period, target, recorded, id")
                    .unwrap();
                let rows = q
                    .query_map(params![chain_id, min_p], |r| {
                        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, Option<f64>>(3)?, r.get::<_, Option<String>>(4)?))
                    })
                    .unwrap();
                for (id, p, t, v, text) in rows.flatten() {
                    let v = opt_f(v);
                    known.insert((p, t), (id, v, text.unwrap_or_default()));
                    by_period.insert(p, v);
                }
            }
            if changes_mode {
                let prev: Option<(i64, Option<f64>)> = self
                    .db()
                    .query_row(
                        "SELECT period, value FROM facts WHERE chain = ? AND period < ? ORDER BY period DESC, target DESC, recorded DESC, id DESC LIMIT 1",
                        params![chain_id, min_p],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()
                    .ok()
                    .flatten();
                if let Some((p, v)) = prev {
                    by_period.insert(p, opt_f(v));
                }
            }
            let (mut changed_here, mut revised_here) = (0, 0);
            let (mut first_ins, mut last_ins) = (i64::MAX, i64::MIN);
            let mut months: HashSet<i32> = HashSet::new();
            for o in list {
                let Some(p) = o.period else { continue };
                let t = o.target.unwrap_or(0);
                let mut revises = 0i64;
                if let Some((sid, sv, st)) = known.get(&(p, t)) {
                    if same(*sv, o.value) && *st == o.text {
                        continue; // already known
                    }
                    // nothing is refused: a new figure, even one the period had before, is a revision
                    revises = *sid;
                } else if changes_mode {
                    // keep only changes: skip when equal to the latest value before this period
                    if let Some((_, pv)) = by_period.range(..p).next_back() {
                        if same(*pv, o.value) {
                            continue;
                        }
                    }
                }
                let r = self.db().prepare_cached(
                    "INSERT INTO facts(chain, revises, period, target, at, recorded, value, text, origin, note) VALUES(?,?,?,?,?,?,?,?,?,?)",
                ).and_then(|mut q| {
                    q.execute(params![
                        chain_id,
                        if revises != 0 { Some(revises) } else { None },
                        p,
                        t,
                        o.at,
                        now,
                        val(o.value),
                        o.text,
                        origin,
                        o.note
                    ])
                });
                if let Err(e) = r {
                    log::warn!("[macro-data] insert: {e}");
                    continue;
                }
                let id = self.db().last_insert_rowid();
                known.insert((p, t), (id, o.value, o.text.clone()));
                by_period.insert(p, o.value);
                changed_here += 1;
                if revises != 0 {
                    revised += 1;
                    revised_here += 1;
                } else {
                    added += 1;
                }
                first_ins = first_ins.min(p);
                last_ins = last_ins.max(p);
                months.insert(month_of_ms(p));
            }
            if changed_here > 0 {
                // every new fact sits at or after first_ins in slot order: the links, totals and months before stay
                self.relink(chain_id, Some(first_ins));
                self.add_stats(chain_id, changed_here, revised_here, first_ins, last_ins);
                self.update_monthly(chain_id, &months);
                touched.push(key.to_string());
            }
        }
        let _ = self.db().execute_batch("COMMIT");
        (added, revised, touched)
    }

    // a chain becomes "live" once its first import is over: later facts are observations as they appear
    fn live(&self, chain_id: i64) -> bool {
        self.db().query_row("SELECT 1 FROM facts WHERE chain = ? LIMIT 1", [chain_id], |_| Ok(())).optional().ok().flatten().is_some()
    }
    // each slot (period, target) in recorded order: the first fact revises nothing, an exact repeat of the slot's latest
    // value is removed, any other fact (a return to an earlier value included) revises the slot's latest
    fn renumber(&self, chain_id: i64) {
        let mut slots: HashMap<(i64, i64), Vec<(i64, f64, String)>> = HashMap::new();
        let mut remove: Vec<i64> = vec![];
        let mut set_revises: Vec<(i64, i64)> = vec![];
        {
            let mut q = self
                .db()
                .prepare("SELECT id, period, target, value, text, revises FROM facts WHERE chain = ? ORDER BY period, target, recorded, id")
                .unwrap();
            let rows = q
                .query_map([chain_id], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, Option<f64>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, Option<i64>>(5)?,
                    ))
                })
                .unwrap();
            for (id, p, t, v, text, rev) in rows.flatten() {
                let v = opt_f(v);
                let text = text.unwrap_or_default();
                let rev = rev.unwrap_or(0);
                let kept = slots.entry((p, t)).or_default();
                if let Some(l) = kept.last() {
                    if same(l.1, v) && l.2 == text {
                        remove.push(id);
                        continue;
                    }
                }
                let want = kept.last().map(|l| l.0).unwrap_or(0);
                if rev != want {
                    set_revises.push((id, want));
                }
                kept.push((id, v, text));
            }
        }
        for id in remove {
            let _ = self.db().execute("DELETE FROM facts WHERE id = ?", [id]);
        }
        for (id, r) in set_revises {
            let _ = self.db().execute("UPDATE facts SET revises = ? WHERE id = ?", params![if r != 0 { Some(r) } else { None }, id]);
        }
    }
    // prev = the fact before in (period, target, recorded) order; only rows whose link changed are written. With `from`,
    // only the facts dated from it on are walked, starting from the last one before.
    fn relink(&self, chain_id: i64, from: Option<i64>) {
        let mut before = 0i64;
        if let Some(f) = from {
            before = self
                .db()
                .query_row(
                    "SELECT id FROM facts WHERE chain = ? AND period < ? ORDER BY period DESC, target DESC, recorded DESC, id DESC LIMIT 1",
                    params![chain_id, f],
                    |r| r.get(0),
                )
                .optional()
                .ok()
                .flatten()
                .unwrap_or(0);
        }
        let mut fix: Vec<(i64, i64)> = vec![];
        {
            let mut q = self.db().prepare_cached("SELECT id, prev FROM facts WHERE chain = ? AND period >= ? ORDER BY period, target, recorded, id").unwrap();
            let rows = q.query_map(params![chain_id, from.unwrap_or(i64::MIN)], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?))).unwrap();
            for (id, prev) in rows.flatten() {
                if prev.unwrap_or(0) != before {
                    fix.push((id, before));
                }
                before = id;
            }
        }
        let mut u = self.db().prepare_cached("UPDATE facts SET prev = ? WHERE id = ?").unwrap();
        for (id, prev) in fix {
            let _ = u.execute(params![if prev != 0 { Some(prev) } else { None }, id]);
        }
    }

    /// One-time repair (meta repair.sources = 1) of what was recorded before 2026-11-16, when one chain could mix sources
    /// and periods (see the Qt store for the full list). Touched chains are renumbered, relinked and counted again.
    pub fn repair_sources(&mut self) -> bool {
        if self.db.is_none() {
            return false;
        }
        let done: Option<String> = self.db().query_row("SELECT v FROM meta WHERE k = 'repair.sources'", [], |r| r.get(0)).optional().ok().flatten();
        if done.as_deref() == Some("1") {
            return false;
        }
        let mut drop: HashSet<i64> = HashSet::new();
        let mut touched: HashSet<i64> = HashSet::new();
        // flat settlement bars: open / high / low copies of the close
        struct Px {
            ids: Vec<i64>,
            chains: Vec<i64>,
            values: Vec<f64>,
            fields: Vec<String>,
        }
        let mut bars: HashMap<String, Px> = HashMap::new();
        {
            let mut q = self
                .db()
                .prepare(
                    "SELECT f.id, c.key, f.period, f.recorded, f.value, f.chain FROM facts f JOIN chains c ON c.id = f.chain \
                     WHERE c.family = 'prices' AND f.revises IS NOT NULL",
                )
                .unwrap();
            let rows = q
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, Option<f64>>(4)?, r.get::<_, i64>(5)?)))
                .unwrap();
            for (id, key, period, recorded, v, chain) in rows.flatten() {
                let parts: Vec<&str> = key.split(':').collect();
                let k = format!("{}|{}|{}", parts.get(1).unwrap_or(&""), period, recorded);
                let b = bars.entry(k).or_insert(Px { ids: vec![], chains: vec![], values: vec![], fields: vec![] });
                b.ids.push(id);
                b.chains.push(chain);
                b.values.push(v.unwrap_or(0.0));
                b.fields.push(parts.get(2).unwrap_or(&"").to_string());
            }
        }
        for b in bars.values() {
            if b.ids.len() != 4 {
                continue;
            }
            if !b.values.iter().all(|v| same(*v, b.values[0])) {
                continue;
            }
            for i in 0..4 {
                if b.fields[i] != "close" {
                    drop.insert(b.ids[i]);
                    touched.insert(b.chains[i]);
                }
            }
        }
        let _ = self.db().execute_batch("BEGIN");
        // implied path: the later observations of a day become observations of their own hour
        {
            let rows: Vec<(i64, i64, i64)> = {
                let mut q = self
                    .db()
                    .prepare("SELECT f.id, f.chain, f.recorded FROM facts f JOIN chains c ON c.id = f.chain WHERE c.key LIKE 'implied:%' AND f.revises IS NOT NULL")
                    .unwrap();
                let it = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
                it.flatten().collect()
            };
            for (id, chain, recorded) in rows {
                let r = from_ms(recorded);
                let hour = r.date_naive().and_hms_opt(r.hour(), 0, 0).unwrap().and_utc().timestamp_millis();
                let _ = self.db().execute("UPDATE facts SET period = ?, revises = NULL WHERE id = ?", params![hour, id]);
                touched.insert(chain);
            }
        }
        // central-bank feeds written into the BIS rate chains: out of them; the next rates pass records them again
        {
            let mut q = self
                .db()
                .prepare("SELECT f.id, f.chain FROM facts f JOIN chains c ON c.id = f.chain WHERE c.key LIKE 'rate:%' AND IFNULL(f.note, '') NOT LIKE 'BIS %'")
                .unwrap();
            let rows: Vec<(i64, i64)> = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().flatten().collect();
            for (id, chain) in rows {
                drop.insert(id);
                touched.insert(chain);
            }
        }
        let _ = self.db().execute_batch("UPDATE chains SET source = 'BIS WS_CBPOL' WHERE key LIKE 'rate:%' AND key NOT LIKE 'rate:%:%'");
        let priced = [
            ("implied:fed", "computed by Deepwater from CME 30-day fed funds futures (ZQ, via Yahoo Finance)"),
            ("implied:ecb", "computed by Deepwater from CME 3-month €STR futures (ESR, via Yahoo Finance)"),
            ("implied:boc", "computed by Deepwater from Montréal Exchange 3-month CORRA futures (CRA, settlement prices)"),
            ("implied:boe", "computed by Deepwater from the Bank of England's daily OIS (SONIA) instantaneous forward curve"),
            ("implied:boj", "computed by Deepwater from JPX/OSE 3-month TONA futures settlement prices and the BoJ's TONA"),
            ("implied:snb", "computed by Deepwater from Eurex 3M SARON futures (FSR3) daily settlement prices and the SNB's SARON"),
            ("implied:rba", "FinancialJuice probability pictures, read by Deepwater (OCR, validated)"),
            ("implied:rbnz", "FinancialJuice probability pictures, read by Deepwater (OCR, validated)"),
        ];
        for (key, en) in priced {
            let _ = self.db().execute("UPDATE chains SET source = ? WHERE key = ?", params![en, key]);
        }
        // calendar actuals and decisions: recorded again, one chain per source
        let rebuilt: Vec<i64> = {
            let mut q = self.db().prepare("SELECT id FROM chains WHERE (family = 'calendar' AND kind = 'actual') OR key LIKE 'decision:%'").unwrap();
            let v: Vec<i64> = q.query_map([], |r| r.get(0)).unwrap().flatten().collect();
            v
        };
        for id in &drop {
            let _ = self.db().execute("DELETE FROM facts WHERE id = ?", [id]);
        }
        for c in &rebuilt {
            for sql in ["DELETE FROM facts WHERE chain = ?", "DELETE FROM chain_stats WHERE chain = ?", "DELETE FROM facts_monthly WHERE chain = ?", "DELETE FROM chains WHERE id = ?"] {
                let _ = self.db().execute(sql, [c]);
            }
            touched.remove(c);
        }
        // the consensus chains pointed at the old actual chain
        let _ = self.db().execute_batch(
            "UPDATE chains SET target_chain = target_chain || ':forexfactory' WHERE family = 'calendar' AND kind = 'consensus' \
             AND target_chain NOT LIKE '%:forexfactory'",
        );
        if !rebuilt.is_empty() {
            let _ = self.db().execute_batch("DELETE FROM meta WHERE k IN ('last.calendar', 'last.rates')");
        }
        for c in &touched {
            self.renumber(*c);
            self.relink(*c, None);
            self.stats(*c);
            self.monthly(*c);
        }
        let _ = self.db().execute_batch("INSERT INTO meta(k, v) VALUES('repair.sources', '1') ON CONFLICT(k) DO UPDATE SET v = excluded.v");
        let _ = self.db().execute_batch("COMMIT");
        log::info!(
            "[macro-data] repair: {} facts taken out (settlement-close copies, feeds in BIS chains), {} chains renumbered, {} calendar and decision chains to record again by source",
            drop.len(),
            touched.len(),
            rebuilt.len()
        );
        true
    }

    /// One-time repair (meta repair.bisfeed = 1): central-bank feed values written as BIS figures into the BIS chains
    /// before 2026-11-16. `keep`: per BIS chain, the raw BIS series (period ms → value). -1: already done.
    pub fn prune_bis_chains(&mut self, keep: &HashMap<String, HashMap<i64, f64>>) -> i32 {
        if self.db.is_none() {
            return -1;
        }
        let done: Option<String> = self.db().query_row("SELECT v FROM meta WHERE k = 'repair.bisfeed'", [], |r| r.get(0)).optional().ok().flatten();
        if done.as_deref() == Some("1") {
            return -1;
        }
        let _ = self.db().execute_batch("BEGIN");
        let mut dropped = 0;
        let mut touched: Vec<i64> = vec![];
        for (key, points) in keep {
            if points.is_empty() || key.matches(':').count() != 1 || !key.starts_with("rate:") {
                continue;
            }
            let Some(chain_id) = self.db().query_row("SELECT id FROM chains WHERE key = ?", [key], |r| r.get::<_, i64>(0)).optional().ok().flatten() else {
                continue;
            };
            let first = points.keys().copied().min().unwrap_or(i64::MAX);
            let rows: Vec<(i64, i64, Option<f64>, i64)> = {
                let mut q = self.db().prepare("SELECT id, period, value, recorded FROM facts WHERE chain = ? AND IFNULL(note, '') LIKE 'BIS %'").unwrap();
                let v: Vec<_> = q.query_map([chain_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap().flatten().collect();
                v
            };
            let mut here = 0;
            for (id, period, v, recorded) in rows {
                if period < first {
                    continue;
                }
                let v = opt_f(v);
                if let Some(k) = points.get(&period) {
                    if same(*k, v) {
                        continue;
                    }
                }
                // the feed's signature: recorded during the month it is dated
                let pm = from_ms(period).date_naive();
                let next_month = month_date(month_index(pm) + 1);
                if from_ms(recorded).date_naive() >= next_month {
                    continue;
                }
                let _ = self.db().execute("DELETE FROM facts WHERE id = ?", [id]);
                here += 1;
            }
            if here > 0 {
                dropped += here;
                touched.push(chain_id);
            }
        }
        for c in &touched {
            self.renumber(*c);
            self.relink(*c, None);
            self.stats(*c);
            self.monthly(*c);
        }
        let _ = self.db().execute_batch("INSERT INTO meta(k, v) VALUES('repair.bisfeed', '1') ON CONFLICT(k) DO UPDATE SET v = excluded.v");
        let _ = self.db().execute_batch("COMMIT");
        log::info!("[macro-data] repair: {dropped} central-bank feed values taken out of {} BIS rate chains", touched.len());
        dropped
    }

    // databases written before facts_monthly existed: every chain, once
    pub fn needs_monthly(&self) -> bool {
        if self.db.is_none() {
            return false;
        }
        self.db()
            .query_row("SELECT (SELECT COUNT(*) FROM facts_monthly) = 0 AND EXISTS(SELECT 1 FROM facts)", [], |r| r.get::<_, bool>(0))
            .unwrap_or(false)
    }
    pub fn backfill_monthly(&mut self) {
        let ids: Vec<i64> = {
            let mut q = self.db().prepare("SELECT id FROM chains").unwrap();
            let v: Vec<i64> = q.query_map([], |r| r.get(0)).unwrap().flatten().collect();
            v
        };
        let _ = self.db().execute_batch("BEGIN");
        for id in ids {
            if self.stop.load(Ordering::Relaxed) {
                let _ = self.db().execute_batch("ROLLBACK");
                return;
            }
            self.monthly(id);
        }
        let _ = self.db().execute_batch("COMMIT");
    }
    fn forecast_kind(&self, chain_id: i64) -> bool {
        let k: String = self.db().query_row("SELECT kind FROM chains WHERE id = ?", [chain_id], |r| r.get::<_, Option<String>>(0)).ok().flatten().unwrap_or_default();
        k == "forecast" || k == "consensus" || k == "implied"
    }
    // monthly cells (ranks not set) from facts rows (period, target, value, revised) in slot order
    fn cells_of(rows: impl Iterator<Item = (i64, i64, Option<f64>, bool)>, fc: bool) -> BTreeMap<i32, MonthCell> {
        let mut by_slot: BTreeMap<(i64, i64), (f64, i32, i32)> = BTreeMap::new();
        for (p, t, v, rev) in rows {
            let key = if fc { (if t != 0 { t } else { p }, 0) } else { (p, t) };
            let s = by_slot.entry(key).or_insert((f64::NAN, 0, 0));
            s.0 = opt_f(v);
            s.1 += 1;
            if rev {
                s.2 += 1;
            }
        }
        let mut months: BTreeMap<i32, MonthCell> = BTreeMap::new();
        for (k, s) in by_slot {
            if s.0.is_nan() {
                continue;
            }
            let m = month_of_ms(k.0);
            let c = months.entry(m).or_insert(MonthCell { count: 0, revisions: 0, ..Default::default() });
            c.month = m;
            c.value = s.0 as f32;
            c.count += s.1;
            c.revisions += s.2;
        }
        months
    }
    // ranks: mean position of equal values, scaled to 0..1
    fn rank(months: &mut BTreeMap<i32, MonthCell>) {
        let mut sorted: Vec<f32> = months.values().map(|c| c.value).collect();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let n = sorted.len();
        for c in months.values_mut() {
            let lo = sorted.partition_point(|x| *x < c.value);
            let hi = sorted.partition_point(|x| *x <= c.value);
            c.rank = if n > 1 { ((lo + hi) as f64 - 1.0) / 2.0 / (n as f64 - 1.0) } else { 0.5 } as f32;
        }
    }
    fn facts_rows(&self, sql: &str, p: &[&dyn rusqlite::ToSql]) -> Vec<(i64, i64, Option<f64>, bool)> {
        let mut q = self.db().prepare_cached(sql).unwrap();
        let v: Vec<_> = q.query_map(p, |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<f64>>(2)?, r.get::<_, bool>(3)?))).unwrap().flatten().collect();
        v
    }
    /// After facts were added in `touched` months: those months are rebuilt from their facts, the others read back from
    /// facts_monthly, every rank recomputed and only the rows that differ written. Same cells as monthly().
    fn update_monthly(&self, chain_id: i64, touched: &HashSet<i32>) {
        if self.forecast_kind(chain_id) {
            return self.monthly(chain_id);
        }
        let stored: BTreeMap<i32, MonthCell> = {
            let mut q = self.db().prepare_cached("SELECT month, value, rank, n, rev FROM facts_monthly WHERE chain = ?").unwrap();
            let v: BTreeMap<i32, MonthCell> = q
                .query_map([chain_id], |r| {
                    Ok(MonthCell {
                        month: r.get(0)?,
                        value: r.get::<_, Option<f64>>(1)?.unwrap_or(f64::NAN) as f32,
                        rank: r.get::<_, Option<f64>>(2)?.unwrap_or(0.5) as f32,
                        count: r.get::<_, Option<i32>>(3)?.unwrap_or(0),
                        revisions: r.get::<_, Option<i32>>(4)?.unwrap_or(0),
                    })
                })
                .unwrap()
                .flatten()
                .map(|c| (c.month, c))
                .collect();
            v
        };
        if stored.is_empty() {
            return self.monthly(chain_id);
        }
        let mut months = stored.clone();
        for &m in touched {
            months.remove(&m);
            let a = day_ms(month_date(m));
            let b = day_ms(month_date(m + 1));
            let rows = self.facts_rows(
                "SELECT period, target, value, revises IS NOT NULL FROM facts WHERE chain = ? AND period >= ? AND period < ? ORDER BY period, target, recorded, id",
                &[&chain_id, &a, &b],
            );
            let rebuilt = Self::cells_of(rows.into_iter(), false);
            if let Some(c) = rebuilt.get(&m) {
                months.insert(m, *c);
            }
        }
        Self::rank(&mut months);
        for m in stored.keys() {
            if !months.contains_key(m) {
                let _ = self.db().execute("DELETE FROM facts_monthly WHERE chain = ? AND month = ?", params![chain_id, m]);
            }
        }
        let mut w = self
            .db()
            .prepare_cached(
                "INSERT INTO facts_monthly(chain, month, value, rank, n, rev) VALUES(?,?,?,?,?,?) ON CONFLICT(chain, month) DO UPDATE SET \
                 value = excluded.value, rank = excluded.rank, n = excluded.n, rev = excluded.rev",
            )
            .unwrap();
        for c in months.values() {
            if let Some(s) = stored.get(&c.month) {
                if s.value == c.value && s.rank == c.rank && s.count == c.count && s.revisions == c.revisions {
                    continue;
                }
            }
            let _ = w.execute(params![chain_id, c.month, c.value as f64, c.rank as f64, c.count, c.revisions]);
        }
    }
    fn monthly(&self, chain_id: i64) {
        let fc = self.forecast_kind(chain_id);
        let rows = self.facts_rows("SELECT period, target, value, revises IS NOT NULL FROM facts WHERE chain = ? ORDER BY period, target, recorded, id", &[&chain_id]);
        let mut months = Self::cells_of(rows.into_iter(), fc);
        Self::rank(&mut months);
        let _ = self.db().execute("DELETE FROM facts_monthly WHERE chain = ?", [chain_id]);
        let mut ins = self.db().prepare_cached("INSERT INTO facts_monthly(chain, month, value, rank, n, rev) VALUES(?,?,?,?,?,?)").unwrap();
        for c in months.values() {
            let _ = ins.execute(params![chain_id, c.month, c.value as f64, c.rank as f64, c.count, c.revisions]);
        }
    }
    fn stats(&self, chain_id: i64) {
        let _ = self.db().execute(
            "INSERT INTO chain_stats(chain, count, revisions, first, last) SELECT ?, COUNT(*), SUM(revises IS NOT NULL), \
             MIN(period), MAX(period) FROM facts WHERE chain = ? ON CONFLICT(chain) DO UPDATE SET count = excluded.count, \
             revisions = excluded.revisions, first = excluded.first, last = excluded.last",
            params![chain_id, chain_id],
        );
    }
    // `inserted` new facts (`revisions` of them revise a slot) dated first..last: the totals move by that much; a chain
    // without totals yet is counted in full
    fn add_stats(&self, chain_id: i64, inserted: i32, revisions: i32, first: i64, last: i64) {
        let n = self.db().execute(
            "UPDATE chain_stats SET count = count + ?, revisions = revisions + ?, first = MIN(first, ?), last = MAX(last, ?) \
             WHERE chain = ? AND count > 0 AND first IS NOT NULL AND last IS NOT NULL AND revisions IS NOT NULL",
            params![inserted, revisions, first, last, chain_id],
        );
        if !matches!(n, Ok(1)) {
            self.stats(chain_id);
        }
    }
}

// ------------------------------------------------------------------------------------------------ store
pub struct Store {
    path: PathBuf,
    tx: Mutex<mpsc::Sender<Job>>,
    pending: AtomicI64,
}

static STOP: AtomicBool = AtomicBool::new(false);

static STORE: OnceLock<Store> = OnceLock::new();

/// Closing (the Qt app's Store at aboutToQuit): a backfill stops, the batch being written and the ones queued (a
/// calendar actual that arrived just before quit) are written, then the writer is idle. No timeout, as the Qt app: a
/// writer cut inside SQLite could lose the batch.
pub fn shutdown() {
    let Some(s) = STORE.get() else { return };
    STOP.store(true, Ordering::SeqCst);
    let (tx, rx) = mpsc::channel::<()>();
    s.queue(move |_| {
        let _ = tx.send(());
    });
    let _ = rx.recv();
}

pub fn store() -> &'static Store {
    STORE.get_or_init(|| Store::open(dw_core::paths::data("macro-data").join("macro-data.sqlite"), true))
}

impl Store {
    /// Opens (creating) the database at `path` and starts its writer. `repairs`: the one-time repairs and the monthly
    /// backfill of an older database are queued (the app's store; tests may skip them).
    pub fn open(path: PathBuf, repairs: bool) -> Store {
        // before 2026-11-18 the database was facts/facts.sqlite
        if path == dw_core::paths::data("macro-data").join("macro-data.sqlite") {
            dw_core::paths::move_database(&dw_core::paths::data("").join("facts").join("facts.sqlite"), &path);
        }
        let (tx, rx) = mpsc::channel::<Job>();
        let (ready_tx, ready_rx) = mpsc::channel::<()>();
        let p = path.clone();
        std::thread::Builder::new()
            .name("macrodata-writer".into())
            .spawn(move || {
                let mut w = Writer::open(&p, &STOP);
                let _ = ready_tx.send(());
                while let Ok(job) = rx.recv() {
                    job(&mut w);
                }
            })
            .expect("macrodata writer");
        let _ = ready_rx.recv();
        let s = Store { path, tx: Mutex::new(tx), pending: AtomicI64::new(0) };
        if repairs {
            // chains that mixed sources or periods before 2026-11-16 (false revisions): once
            s.queue(|w| {
                if w.repair_sources() {
                    changed(&[]);
                    dw_core::events::emit("macrodata", serde_json::json!({ "kind": "monthly" }));
                }
            });
            // monthly cells of a database written before they existed: built in the background
            s.queue(|w| {
                if !w.needs_monthly() {
                    return;
                }
                w.backfill_monthly();
                dw_core::events::emit("macrodata", serde_json::json!({ "kind": "monthly" }));
            });
        }
        s
    }
    pub fn path(&self) -> &PathBuf {
        &self.path
    }
    fn queue(&self, f: impl FnOnce(&mut Writer) + Send + 'static) {
        let _ = self.tx.lock().send(Box::new(f));
    }
    /// Runs on the writer and returns its result.
    pub async fn on_writer<R: Send + 'static>(&self, f: impl FnOnce(&mut Writer) -> R + Send + 'static) -> R {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.queue(move |w| {
            let _ = tx.send(f(w));
        });
        rx.await.expect("macrodata writer gone")
    }
    /// Asynchronous write: (added, revised). `changed` is announced when chains got new facts.
    pub async fn add(&self, chains: Vec<ChainDef>, obs: Vec<Obs>) -> (i32, i32) {
        self.pending.fetch_add(1, Ordering::SeqCst);
        let (a, r, keys) = self.on_writer(move |w| w.write(&chains, &obs)).await;
        self.pending.fetch_sub(1, Ordering::SeqCst);
        if !keys.is_empty() {
            changed(&keys);
        }
        (a, r)
    }
    /// Writes in the background (calendar actuals as they arrive).
    pub fn add_detached(&'static self, chains: Vec<ChainDef>, obs: Vec<Obs>) {
        tokio::spawn(async move {
            self.add(chains, obs).await;
        });
    }
    pub fn busy(&self) -> bool {
        self.pending.load(Ordering::SeqCst) > 0
    }
    pub async fn set_meta(&self, k: &str, v: &str) {
        let (k, v) = (k.to_string(), v.to_string());
        self.on_writer(move |w| w.set_meta(&k, &v)).await
    }
    pub async fn repair_bis_chains(&self, keep: HashMap<String, HashMap<i64, f64>>) {
        self.pending.fetch_add(1, Ordering::SeqCst);
        let dropped = self.on_writer(move |w| w.prune_bis_chains(&keep)).await;
        self.pending.fetch_sub(1, Ordering::SeqCst);
        if dropped > 0 {
            changed(&[]);
            dw_core::events::emit("macrodata", serde_json::json!({ "kind": "monthly" }));
        }
    }

    // ---- reads (any thread; one read-only connection per call)
    fn reader(&self) -> Option<Connection> {
        let c = Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
        let _ = c.busy_timeout(std::time::Duration::from_millis(2000));
        Some(c)
    }
    fn chain_of(r: &rusqlite::Row) -> rusqlite::Result<Chain> {
        let s = |i: usize| -> rusqlite::Result<String> { Ok(r.get::<_, Option<String>>(i)?.unwrap_or_default()) };
        Ok(Chain {
            id: r.get(0)?,
            def: ChainDef {
                key: s(1)?,
                family: s(2)?,
                subject: s(3)?,
                indicator: s(4)?,
                kind: s(5)?,
                source: s(6)?,
                unit: s(7)?,
                freq: s(8)?,
                mode: s(9)?,
                target_chain: s(10)?,
            },
            count: r.get(11)?,
            revisions: r.get(12)?,
            first: r.get(13)?,
            last: r.get(14)?,
        })
    }
    const CHAIN_COLS: &'static str = "SELECT c.id, c.key, c.family, c.subject, c.indicator, c.kind, c.source, c.unit, c.freq, c.mode, c.target_chain, \
         IFNULL(s.count, 0), IFNULL(s.revisions, 0), IFNULL(s.first, 0), IFNULL(s.last, 0) FROM chains c LEFT JOIN chain_stats s ON s.chain = c.id";
    pub fn chains(&self) -> Vec<Chain> {
        let Some(db) = self.reader() else { return vec![] };
        let Ok(mut q) = db.prepare(&format!("{} ORDER BY c.family, c.subject, c.indicator, c.kind", Self::CHAIN_COLS)) else { return vec![] };
        let v: Vec<Chain> = q.query_map([], Self::chain_of).map(|it| it.flatten().collect()).unwrap_or_default();
        v
    }
    pub fn chain(&self, key: &str) -> Option<Chain> {
        let db = self.reader()?;
        db.query_row(&format!("{} WHERE c.key = ?", Self::CHAIN_COLS), [key], Self::chain_of).optional().ok().flatten()
    }
    fn fact_of(r: &rusqlite::Row) -> rusqlite::Result<Fact> {
        Ok(Fact {
            id: r.get(0)?,
            chain: r.get(1)?,
            prev: r.get::<_, Option<i64>>(2)?.unwrap_or(0),
            revises: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
            period: r.get(4)?,
            target: r.get::<_, Option<i64>>(5)?.unwrap_or(0),
            at: r.get::<_, Option<i64>>(6)?.unwrap_or(0),
            recorded: r.get::<_, Option<i64>>(7)?.unwrap_or(0),
            value: opt_f(r.get(8)?),
            text: r.get::<_, Option<String>>(9)?.unwrap_or_default(),
            origin: r.get::<_, Option<String>>(10)?.unwrap_or_default(),
            note: r.get::<_, Option<String>>(11)?.unwrap_or_default(),
        })
    }
    /// period order
    pub fn facts(&self, chain_id: i64) -> Vec<Fact> {
        let Some(db) = self.reader() else { return vec![] };
        let Ok(mut q) = db.prepare(
            "SELECT id, chain, prev, revises, period, target, at, recorded, value, text, origin, note FROM facts WHERE chain = ? ORDER BY period, target, recorded, id",
        ) else {
            return vec![];
        };
        let v: Vec<Fact> = q.query_map([chain_id], Self::fact_of).map(|it| it.flatten().collect()).unwrap_or_default();
        v
    }
    pub fn fact(&self, id: i64) -> Option<Fact> {
        let db = self.reader()?;
        db.query_row("SELECT id, chain, prev, revises, period, target, at, recorded, value, text, origin, note FROM facts WHERE id = ?", [id], Self::fact_of)
            .optional()
            .ok()
            .flatten()
    }
    pub fn meta(&self, k: &str) -> String {
        self.reader()
            .and_then(|db| db.query_row("SELECT v FROM meta WHERE k = ?", [k], |r| r.get::<_, Option<String>>(0)).optional().ok().flatten().flatten())
            .unwrap_or_default()
    }
    pub fn total_facts(&self) -> i64 {
        self.reader().and_then(|db| db.query_row("SELECT IFNULL(SUM(count), 0) FROM chain_stats", [], |r| r.get(0)).ok()).unwrap_or(0)
    }
    /// The monthly cells of the given chains (all when `ids` is None), ascending months.
    pub fn monthly(&self, ids: Option<&[i64]>) -> HashMap<i64, Vec<MonthCell>> {
        let mut out: HashMap<i64, Vec<MonthCell>> = HashMap::new();
        let Some(db) = self.reader() else { return out };
        let want: Option<HashSet<i64>> = ids.map(|v| v.iter().copied().collect());
        let Ok(mut q) = db.prepare("SELECT chain, month, value, rank, n, rev FROM facts_monthly ORDER BY chain, month") else { return out };
        let rows = q.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                MonthCell {
                    month: r.get(1)?,
                    value: r.get::<_, Option<f64>>(2)?.unwrap_or(f64::NAN) as f32,
                    rank: r.get::<_, Option<f64>>(3)?.unwrap_or(0.5) as f32,
                    count: r.get::<_, Option<i32>>(4)?.unwrap_or(0),
                    revisions: r.get::<_, Option<i32>>(5)?.unwrap_or(0),
                },
            ))
        });
        if let Ok(rows) = rows {
            for (chain, c) in rows.flatten() {
                if want.as_ref().map(|w| w.contains(&chain)).unwrap_or(true) {
                    out.entry(chain).or_default().push(c);
                }
            }
        }
        out
    }
}

fn changed(keys: &[String]) {
    dw_core::events::emit("macrodata", serde_json::json!({ "kind": "changed", "keys": keys }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> Store {
        static N: AtomicI64 = AtomicI64::new(0);
        let dir = std::env::temp_dir().join(format!("dw-macrodata-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Store::open(dir.join("m.sqlite"), false)
    }
    fn day(y: i32, m: u32, d: u32) -> i64 {
        day_ms(NaiveDate::from_ymd_opt(y, m, d).unwrap())
    }

    #[tokio::test]
    async fn chains_link_revise_and_keep_changes_only() {
        let st = tmp();
        let mut d = ChainDef::new();
        d.key = "rate:us".into();
        d.family = "rates".into();
        d.kind = "actual".into();
        d.mode = "changes".into();
        d.freq = "E".into();
        let mut obs = vec![];
        for (m, v) in [(1, 5.0), (2, 5.0), (3, 5.25), (4, 5.25), (5, 5.0)] {
            let mut o = Obs::new("rate:us");
            o.period = Some(day(2024, m, 1));
            o.value = v;
            obs.push(o);
        }
        let (a, r) = st.add(vec![d.clone()], obs).await;
        assert_eq!((a, r), (3, 0)); // a fact only when the value changes
        let c = st.chain("rate:us").unwrap();
        assert_eq!(c.count, 3);
        let f = st.facts(c.id);
        assert_eq!(f.len(), 3);
        assert_eq!(f[0].prev, 0);
        assert_eq!(f[1].prev, f[0].id);
        assert_eq!(f[2].prev, f[1].id);
        assert!(f.iter().all(|x| x.origin == "import"));
        // a new value for March: a revision, linked after the March fact
        let mut o = Obs::new("rate:us");
        o.period = Some(day(2024, 3, 1));
        o.value = 5.5;
        let (a, r) = st.add(vec![], vec![o.clone()]).await;
        assert_eq!((a, r), (0, 1));
        let f = st.facts(c.id);
        assert_eq!(f.len(), 4);
        assert_eq!(f[2].revises, f[1].id);
        assert_eq!(f[2].origin, "live");
        assert_eq!(f[3].prev, f[2].id);
        // the same again: nothing
        assert_eq!(st.add(vec![], vec![o]).await, (0, 0));
        let c = st.chain("rate:us").unwrap();
        assert_eq!((c.count, c.revisions), (4, 1));
        // monthly cells: the latest value of each month, ranked
        let m = st.monthly(Some(&[c.id]));
        let cells = &m[&c.id];
        assert_eq!(cells.len(), 3);
        assert_eq!(cells[1].value, 5.5);
        assert_eq!(cells[1].rank, 1.0);
        assert_eq!(cells[1].revisions, 1);
        assert_eq!(cells[0].rank, 0.25); // 5.0 twice: mean position
    }

    #[tokio::test]
    async fn forecasts_sit_on_their_target_month() {
        let st = tmp();
        let mut d = ChainDef::new();
        d.key = "fc:ing:EURUSD".into();
        d.kind = "forecast".into();
        d.family = "forecasts".into();
        let mut a = Obs::new(&d.key);
        a.period = Some(day(2024, 1, 10));
        a.target = Some(day(2024, 6, 30));
        a.value = 1.10;
        let mut b = a.clone();
        b.period = Some(day(2024, 2, 10));
        b.value = 1.12;
        st.add(vec![d.clone()], vec![a, b]).await;
        let c = st.chain(&d.key).unwrap();
        let m = st.monthly(Some(&[c.id]));
        let cells = &m[&c.id];
        assert_eq!(cells.len(), 1);
        assert_eq!(cells[0].month, month_index(NaiveDate::from_ymd_opt(2024, 6, 1).unwrap()));
        assert!((cells[0].value - 1.12).abs() < 1e-6);
        assert_eq!(cells[0].count, 2);
    }
}
