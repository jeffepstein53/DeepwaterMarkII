//! The trading journal (the Qt app's src/account/Journal): accounts and their closed trades, one JSON file
//! `<data>/account/journal.json` (the Qt app's file and format, written atomically). One account is selected at a time
//! (settings key `account.track-record.account`). Trades come from statement imports, the live bridge (EA / cBot files)
//! or the LOG TRADE form. A "Demo account · sample trades" exists only when the user adds it explicitly.
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use dw_core::i18n::{tr, trf};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Long,
    Short,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trade {
    /// Unique in the account ("mt4:12345", "manual:<uuid>", "sample-01").
    pub id: String,
    /// As the broker writes it ("EURUSD", "XAUUSD.r", "US100").
    pub symbol: String,
    pub side: Side,
    /// UTC.
    pub open: Option<DateTime<Utc>>,
    pub close: Option<DateTime<Utc>>,
    pub entry: f64,
    pub exit: f64,
    pub lots: f64,
    /// NaN when unknown.
    pub sl: f64,
    pub tp: f64,
    /// Gross profit in the account currency (as the broker reports it).
    pub pnl: f64,
    pub commission: f64,
    pub swap: f64,
    pub strategy: String,
    pub comment: String,
    /// manual, mt4, mt5, ctrader, csv, bridge-mt4, bridge-mt5, bridge-ctrader, sample.
    pub source: String,
    pub ticket: String,
    /// Importers only, not stored: the id older versions gave this trade (migrated on import).
    pub legacy_id: String,
}

impl Trade {
    pub fn blank() -> Trade {
        Trade { entry: f64::NAN, exit: f64::NAN, lots: f64::NAN, sl: f64::NAN, tp: f64::NAN, ..Default::default() }
    }
    pub fn net(&self) -> f64 {
        self.pnl + self.commission + self.swap
    }
    /// (exit-entry)/(entry-sl), signed by side; NaN without a stop.
    pub fn r_multiple(&self) -> f64 {
        if !self.sl.is_finite() || !self.entry.is_finite() || !self.exit.is_finite() {
            return f64::NAN;
        }
        let risk = if self.side == Side::Long { self.entry - self.sl } else { self.sl - self.entry };
        if risk <= 0.0 {
            return f64::NAN; // stop at or beyond entry (moved to breakeven / in profit): no initial risk known
        }
        let mv = if self.side == Side::Long { self.exit - self.entry } else { self.entry - self.exit };
        mv / risk
    }
    pub fn held_hours(&self) -> f64 {
        match (self.open, self.close) {
            (Some(o), Some(c)) => (c - o).num_seconds() as f64 / 3600.0,
            _ => f64::NAN,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub currency: String,
    /// Starting balance (sum of deposits); % figures are relative to it (0: unknown).
    pub balance: f64,
    /// Set in the account form: the live sync no longer replaces it with the file's deposits.
    pub balance_by_user: bool,
    /// MT4, MT5, cTrader, Manual, Demo.
    pub platform: String,
    pub broker: String,
    pub login: String,
    pub demo: bool,
    pub last_import: Option<DateTime<Utc>>,
    /// Live sync: the EA / cBot file this account follows.
    pub bridge_file: String,
    /// Sorted by close time ascending.
    pub trades: Vec<Trade>,
    /// Bridge trades the user deleted ("mt4#12345"): the live sync does not add them again.
    pub removed: Vec<String>,
}

pub fn side_name(s: Side) -> &'static str {
    if s == Side::Long { "LONG" } else { "SHORT" }
}

/// "<prefix>:<12 hex digits>" (the Qt app's QUuid prefix).
pub fn new_id(prefix: &str) -> String {
    use sha2::{Digest, Sha256};
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let seed = format!("{}|{}|{}|{:?}", Utc::now().timestamp_nanos_opt().unwrap_or(0), std::process::id(), n, std::thread::current().id());
    let h = hex::encode(Sha256::digest(seed.as_bytes()));
    format!("{prefix}:{}-{}", &h[..8], &h[8..11])
}

// ------------------------------------------------------------------------------------------------- JSON (Qt format)
fn num_out(v: f64) -> Value {
    if v.is_finite() { json!(v) } else { Value::Null }
}
fn num_in(v: Option<&Value>) -> f64 {
    v.and_then(|x| x.as_f64()).unwrap_or(f64::NAN)
}
fn dbl(v: Option<&Value>) -> f64 {
    v.and_then(|x| x.as_f64()).unwrap_or(0.0)
}
fn st(v: Option<&Value>) -> String {
    v.and_then(|x| x.as_str()).unwrap_or("").to_string()
}
/// Qt::ISODate of a UTC time: "2026-11-29T10:00:00Z".
pub fn iso(t: &Option<DateTime<Utc>>) -> String {
    t.map(|t| t.format("%Y-%m-%dT%H:%M:%SZ").to_string()).unwrap_or_default()
}
/// QDateTime::fromString(s, Qt::ISODate).toUTC(): with a zone, or local time without one.
pub fn from_iso(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        return Some(t.with_timezone(&Utc));
    }
    for f in ["%Y-%m-%dT%H:%M:%S%.f%:z", "%Y-%m-%dT%H:%M:%S%z", "%Y-%m-%dT%H:%M%:z"] {
        if let Ok(t) = DateTime::parse_from_str(s, f) {
            return Some(t.with_timezone(&Utc));
        }
    }
    for f in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M"] {
        if let Ok(n) = NaiveDateTime::parse_from_str(s, f) {
            return Local.from_local_datetime(&n).earliest().map(|t| t.with_timezone(&Utc));
        }
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Local.from_local_datetime(&d.and_hms_opt(0, 0, 0)?).earliest().map(|t| t.with_timezone(&Utc));
    }
    None
}

fn trade_json(t: &Trade) -> Value {
    let mut o = Map::new();
    o.insert("id".into(), json!(t.id));
    o.insert("symbol".into(), json!(t.symbol));
    o.insert("side".into(), json!(if t.side == Side::Long { "long" } else { "short" }));
    o.insert("open".into(), json!(iso(&t.open)));
    o.insert("close".into(), json!(iso(&t.close)));
    o.insert("entry".into(), num_out(t.entry));
    o.insert("exit".into(), num_out(t.exit));
    o.insert("lots".into(), num_out(t.lots));
    o.insert("sl".into(), num_out(t.sl));
    o.insert("tp".into(), num_out(t.tp));
    o.insert("pnl".into(), num_out(t.pnl));
    o.insert("commission".into(), num_out(t.commission));
    o.insert("swap".into(), num_out(t.swap));
    if !t.strategy.is_empty() {
        o.insert("strategy".into(), json!(t.strategy));
    }
    if !t.comment.is_empty() {
        o.insert("comment".into(), json!(t.comment));
    }
    o.insert("source".into(), json!(t.source));
    if !t.ticket.is_empty() {
        o.insert("ticket".into(), json!(t.ticket));
    }
    Value::Object(o)
}

pub fn trade_from(o: &Value) -> Trade {
    let mut t = Trade::blank();
    t.id = st(o.get("id"));
    t.symbol = st(o.get("symbol"));
    t.side = if st(o.get("side")).to_lowercase() == "short" { Side::Short } else { Side::Long };
    t.open = from_iso(&st(o.get("open")));
    t.close = from_iso(&st(o.get("close")));
    t.entry = num_in(o.get("entry"));
    t.exit = num_in(o.get("exit"));
    t.lots = num_in(o.get("lots"));
    t.sl = num_in(o.get("sl"));
    t.tp = num_in(o.get("tp"));
    t.pnl = dbl(o.get("pnl"));
    t.commission = dbl(o.get("commission"));
    t.swap = dbl(o.get("swap"));
    t.strategy = st(o.get("strategy"));
    t.comment = st(o.get("comment"));
    t.source = st(o.get("source"));
    t.ticket = st(o.get("ticket"));
    if t.id.is_empty() {
        t.id = new_id(if t.source.is_empty() { "trade" } else { &t.source });
    }
    if t.close.is_none() && t.open.is_some() {
        t.close = t.open; // hand-edited file without a close time (A2)
    }
    t
}

/// "mt4#12345" (bridge-mt4 and mt4 share tickets), or the id without a ticket.
pub fn trade_key(t: &Trade) -> String {
    if t.ticket.is_empty() {
        t.id.clone()
    } else {
        format!("{}#{}", t.source.rsplit('-').next().unwrap_or(""), t.ticket)
    }
}

pub fn sort_trades(l: &mut [Trade]) {
    // stable, by close time (an invalid time first, as Qt's QDateTime ordering)
    l.sort_by(|a, b| a.close.cmp(&b.close));
}

// ------------------------------------------------------------------------------------------------- the journal
pub struct Journal {
    pub accounts: Vec<Account>,
    pub current: String,
    pub error: String,
    pub read_only: bool,
    save_error: bool,
    pub ignored_bridge_files: Vec<String>,
    file: PathBuf,
}

const CURRENT_KEY: &str = "account.track-record.account";

static JOURNAL: OnceLock<Mutex<Journal>> = OnceLock::new();

/// The journal (loaded on first use).
pub fn journal() -> &'static Mutex<Journal> {
    JOURNAL.get_or_init(|| Mutex::new(Journal::open(dw_core::paths::data("account").join("journal.json"))))
}

fn changed() {
    dw_core::events::emit("account", json!({}));
}

impl Journal {
    pub fn open(file: PathBuf) -> Journal {
        let mut j = Journal { accounts: vec![], current: String::new(), error: String::new(), read_only: false, save_error: false,
            ignored_bridge_files: vec![], file };
        j.load();
        j.current = dw_core::settings::string(CURRENT_KEY, "");
        if j.account(&j.current).is_none() {
            j.current = j.accounts.first().map(|a| a.id.clone()).unwrap_or_default();
        }
        j
    }

    pub fn file_path(&self) -> &PathBuf {
        &self.file
    }

    // A journal that cannot be read is never overwritten (A10): it is copied aside first (journal.json.bad-<time>), and
    // when even that fails nothing is written until the user fixes or moves the file.
    fn load(&mut self) {
        let path = self.file.clone();
        if !path.exists() {
            return;
        }
        let mut problem = String::new();
        let mut doc = Value::Null;
        match std::fs::read(&path) {
            Err(e) => problem = e.to_string(),
            Ok(b) => match serde_json::from_slice::<Value>(&b) {
                Err(e) => problem = format!("{e}"),
                Ok(v) => {
                    if !v.is_object() || v.get("accounts").map(|a| !a.is_array()).unwrap_or(false) {
                        problem = tr("account", "not a Deepwater journal");
                    } else {
                        doc = v;
                    }
                }
            },
        }
        if !problem.is_empty() {
            let bad = PathBuf::from(format!("{}.bad-{}", path.display(), Local::now().format("%Y%m%d-%H%M%S")));
            if std::fs::copy(&path, &bad).is_ok() {
                self.error = trf("account", "The trading journal could not be read (%1). It was kept as %2 and the journal starts empty.",
                    &[&problem, &bad.display().to_string()]);
            } else {
                self.read_only = true;
                self.error = trf("account", "The trading journal could not be read (%1) nor copied aside. Deepwater will not write it until the file is fixed or moved: %2",
                    &[&problem, &path.display().to_string()]);
            }
            return;
        }
        if let Some(a) = doc.get("ignoredBridgeFiles").and_then(|v| v.as_array()) {
            self.ignored_bridge_files = a.iter().filter_map(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string).collect();
        }
        for o in doc.get("accounts").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
            let mut a = Account {
                id: st(o.get("id")),
                name: st(o.get("name")),
                currency: o.get("currency").and_then(|v| v.as_str()).unwrap_or("USD").to_string(),
                balance: dbl(o.get("balance")),
                platform: st(o.get("platform")),
                broker: st(o.get("broker")),
                login: st(o.get("login")),
                demo: o.get("demo").and_then(|v| v.as_bool()).unwrap_or(false),
                last_import: from_iso(&st(o.get("lastImport"))),
                bridge_file: st(o.get("bridgeFile")),
                balance_by_user: o.get("balanceByUser").and_then(|v| v.as_bool()).unwrap_or(false),
                ..Default::default()
            };
            a.removed = o.get("removed").and_then(|v| v.as_array()).map(|r| r.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
            a.trades = o.get("trades").and_then(|v| v.as_array()).map(|r| r.iter().map(trade_from).collect()).unwrap_or_default();
            sort_trades(&mut a.trades);
            if !a.id.is_empty() {
                self.accounts.push(a);
            }
        }
    }

    pub fn save(&mut self) -> bool {
        if self.read_only {
            return false; // the unreadable file is still there (error already shown)
        }
        let mut arr = vec![];
        for a in &self.accounts {
            let mut o = Map::new();
            o.insert("id".into(), json!(a.id));
            o.insert("name".into(), json!(a.name));
            o.insert("currency".into(), json!(a.currency));
            o.insert("balance".into(), num_out(a.balance));
            o.insert("platform".into(), json!(a.platform));
            o.insert("broker".into(), json!(a.broker));
            o.insert("login".into(), json!(a.login));
            o.insert("demo".into(), json!(a.demo));
            o.insert("lastImport".into(), json!(iso(&a.last_import)));
            o.insert("bridgeFile".into(), json!(a.bridge_file));
            if a.balance_by_user {
                o.insert("balanceByUser".into(), json!(true));
            }
            if !a.removed.is_empty() {
                o.insert("removed".into(), json!(a.removed));
            }
            o.insert("trades".into(), Value::Array(a.trades.iter().map(trade_json).collect()));
            arr.push(Value::Object(o));
        }
        let mut root = Map::new();
        root.insert("version".into(), json!(1));
        root.insert("accounts".into(), Value::Array(arr));
        if !self.ignored_bridge_files.is_empty() {
            root.insert("ignoredBridgeFiles".into(), json!(self.ignored_bridge_files));
        }
        // QJsonDocument::Indented: four spaces
        let mut buf = Vec::new();
        let fmt = serde_json::ser::PrettyFormatter::with_indent(b"    ");
        let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
        let _ = Value::Object(root).serialize(&mut ser);
        buf.push(b'\n');
        match dw_core::paths::write_atomic(&self.file, &buf) {
            Ok(()) => {
                if self.save_error {
                    self.save_error = false;
                    self.error.clear();
                }
                true
            }
            Err(e) => {
                self.error = trf("account", "The trading journal could not be saved (%1): the last change is only in memory.", &[&e.to_string()]);
                self.save_error = true;
                false
            }
        }
    }

    pub fn account(&self, id: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }
    fn find(&mut self, id: &str) -> Option<&mut Account> {
        self.accounts.iter_mut().find(|a| a.id == id)
    }
    pub fn current(&self) -> Option<&Account> {
        self.account(&self.current)
    }

    pub fn set_current(&mut self, id: &str) {
        if id == self.current || self.account(id).is_none() {
            return;
        }
        self.current = id.to_string();
        dw_core::settings::set_value(CURRENT_KEY, json!(id));
        changed();
    }

    pub fn add_account(&mut self, mut a: Account) -> String {
        if a.id.is_empty() {
            a.id = new_id("acct");
        }
        sort_trades(&mut a.trades);
        let id = a.id.clone();
        self.accounts.push(a);
        self.current = id.clone();
        dw_core::settings::set_value(CURRENT_KEY, json!(id));
        self.save();
        changed();
        id
    }

    /// Name, currency, balance, platform… (keeps trades).
    pub fn update_account(&mut self, u: &Account) {
        let Some(a) = self.find(&u.id) else { return };
        a.name = u.name.clone();
        a.currency = u.currency.clone();
        a.balance = u.balance;
        a.platform = u.platform.clone();
        a.broker = u.broker.clone();
        a.login = u.login.clone();
        a.bridge_file = u.bridge_file.clone();
        a.balance_by_user = u.balance_by_user;
        self.save();
        changed();
    }

    /// A live-sync account: its bridge file is ignored from then on (A11).
    pub fn remove_account(&mut self, id: &str) {
        if let Some(a) = self.account(id) {
            if !a.bridge_file.is_empty() && !self.ignored_bridge_files.contains(&a.bridge_file) {
                let f = a.bridge_file.clone();
                self.ignored_bridge_files.push(f);
            }
        }
        self.accounts.retain(|a| a.id != id);
        if self.current == id {
            self.current = self.accounts.first().map(|a| a.id.clone()).unwrap_or_default();
            dw_core::settings::set_value(CURRENT_KEY, json!(self.current));
        }
        self.save();
        changed();
    }

    pub fn bridge_file_ignored(&self, name: &str) -> bool {
        self.ignored_bridge_files.iter().any(|f| f == name)
    }
    /// The user chose the live-sync folder again.
    pub fn resume_bridge_files(&mut self) {
        if self.ignored_bridge_files.is_empty() {
            return;
        }
        self.ignored_bridge_files.clear();
        self.save();
    }

    /// Adds trades not already in the account (same id, or same ticket+source); returns (added, times fixed).
    /// fix_shift_secs >= 0: trades already there from the same source take the open / close times of `trades` when they
    /// moved by more than that. Bridge trades the user deleted are not added again.
    pub fn add_trades(&mut self, account_id: &str, trades: &[Trade], mark_import: bool, fix_shift_secs: i64) -> (usize, usize) {
        let Some(a) = self.find(account_id) else { return (0, 0) };
        let mut by_id: HashMap<String, usize> = HashMap::new();
        let mut by_ticket: HashMap<String, usize> = HashMap::new();
        for (i, t) in a.trades.iter().enumerate() {
            by_id.insert(t.id.clone(), i);
            if !t.ticket.is_empty() {
                by_ticket.insert(trade_key(t), i);
            }
        }
        let removed: HashSet<String> = a.removed.iter().cloned().collect();
        let (mut added, mut fixed) = (0usize, 0usize);
        let mut touched = false;
        for t in trades {
            let tk = trade_key(t);
            let mut at = by_id.get(&t.id).copied();
            if at.is_none() && !t.ticket.is_empty() {
                at = by_ticket.get(&tk).copied();
            }
            if at.is_none() && !t.legacy_id.is_empty() {
                if let Some(i) = by_id.get(&t.legacy_id).copied() {
                    // a trade imported by an older version (id from the converted times): it takes the new, offset-free id
                    by_id.remove(&t.legacy_id);
                    a.trades[i].id = t.id.clone();
                    by_id.insert(t.id.clone(), i);
                    touched = true;
                    at = Some(i);
                }
            }
            if let Some(i) = at {
                let x = &mut a.trades[i];
                let shift = |p: &Option<DateTime<Utc>>, q: &Option<DateTime<Utc>>| match (p, q) {
                    (Some(p), Some(q)) => (*q - *p).num_seconds().abs(),
                    _ => 1i64 << 40,
                };
                let moved = shift(&x.open, &t.open).max(shift(&x.close, &t.close));
                if fix_shift_secs >= 0 && x.source == t.source && t.close.is_some() && (x.open != t.open || x.close != t.close) && moved > fix_shift_secs {
                    x.open = t.open;
                    x.close = t.close;
                    fixed += 1;
                    touched = true;
                }
                continue;
            }
            if t.source.starts_with("bridge-") && removed.contains(&tk) {
                continue; // deleted by the user (A11)
            }
            let mut n = t.clone();
            n.legacy_id.clear();
            a.trades.push(n);
            let idx = a.trades.len() - 1;
            by_id.insert(t.id.clone(), idx);
            if !t.ticket.is_empty() {
                by_ticket.insert(tk, idx);
            }
            added += 1;
        }
        if mark_import {
            a.last_import = Some(Utc::now());
        }
        if added > 0 || fixed > 0 {
            sort_trades(&mut a.trades);
        }
        if added > 0 || touched || mark_import {
            self.save();
            changed();
        }
        (added, fixed)
    }

    pub fn update_trade(&mut self, account_id: &str, t: &Trade) {
        let Some(a) = self.find(account_id) else { return };
        if let Some(x) = a.trades.iter_mut().find(|x| x.id == t.id) {
            *x = t.clone();
            sort_trades(&mut a.trades);
            self.save();
            changed();
        }
    }

    pub fn remove_trade(&mut self, account_id: &str, trade_id: &str) {
        let Some(a) = self.find(account_id) else { return };
        let n = a.trades.len();
        let keys: Vec<String> = a.trades.iter().filter(|t| t.id == trade_id && t.source.starts_with("bridge-")).map(trade_key).collect();
        for k in keys {
            if !a.removed.contains(&k) {
                a.removed.push(k);
            }
        }
        a.trades.retain(|t| t.id != trade_id);
        if a.trades.len() != n {
            self.save();
            changed();
        }
    }

    /// Adds (or re-selects) the clearly labelled "Demo account · sample trades" with 60 invented trades.
    pub fn add_demo_account(&mut self) -> String {
        if let Some(id) = self.accounts.iter().find(|a| a.demo).map(|a| a.id.clone()) {
            self.set_current(&id);
            return id;
        }
        static DEMO: &str = include_str!("../../../../../resources/account/demo-trades.json");
        let o: Value = serde_json::from_str(DEMO).unwrap_or(Value::Null);
        let mut a = Account {
            name: DEMO_NAME.into(),
            demo: true,
            platform: "Demo".into(),
            currency: o.get("currency").and_then(|v| v.as_str()).unwrap_or("USD").into(),
            balance: o.get("balance").and_then(|v| v.as_f64()).unwrap_or(10000.0),
            last_import: Some(Utc::now()),
            id: "demo".into(),
            ..Default::default()
        };
        a.trades = o.get("trades").and_then(|v| v.as_array()).map(|r| r.iter().map(trade_from).collect()).unwrap_or_default();
        self.add_account(a)
    }
}

pub const DEMO_NAME: &str = "Demo account · sample trades";

#[cfg(test)]
mod tests {
    use super::*;
    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("dw-account-test-{}-{name}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        d.join("journal.json")
    }
    fn trade(id: &str, ticket: &str, src: &str, close: i64) -> Trade {
        let mut t = Trade::blank();
        t.id = id.into();
        t.ticket = ticket.into();
        t.source = src.into();
        t.symbol = "EURUSD".into();
        t.close = Utc.timestamp_opt(close, 0).single();
        t.open = t.close;
        t.pnl = 10.0;
        t
    }
    #[test]
    fn round_trip_and_dedup() {
        crate::test_profile();
        let f = tmp("rt");
        let _ = std::fs::remove_file(&f);
        let mut j = Journal::open(f.clone());
        let id = j.add_account(Account { name: "A".into(), currency: "USD".into(), ..Default::default() });
        let (added, _) = j.add_trades(&id, &[trade("mt4:1", "1", "mt4", 1_700_000_000), trade("mt4:2", "2", "mt4", 1_700_000_100)], true, -1);
        assert_eq!(added, 2);
        // the bridge shares tickets with the statement: not added twice
        let (added, _) = j.add_trades(&id, &[trade("bridge-mt4:1", "1", "bridge-mt4", 1_700_000_000)], true, -1);
        assert_eq!(added, 0);
        // a deleted bridge trade is not added again
        j.add_trades(&id, &[trade("bridge-mt4:9", "9", "bridge-mt4", 1_700_000_900)], true, -1);
        j.remove_trade(&id, "bridge-mt4:9");
        let (added, _) = j.add_trades(&id, &[trade("bridge-mt4:9", "9", "bridge-mt4", 1_700_000_900)], true, -1);
        assert_eq!(added, 0);
        // a corrected offset fixes the times
        let (_, fixed) = j.add_trades(&id, &[trade("mt4:1", "1", "mt4", 1_700_003_600)], true, 0);
        assert_eq!(fixed, 1);
        let j2 = Journal::open(f.clone());
        let a = j2.account(&id).unwrap();
        assert_eq!(a.trades.len(), 2);
        assert_eq!(a.removed, vec!["mt4#9".to_string()]);
        assert!(a.trades[0].sl.is_nan());
        let txt = std::fs::read_to_string(&f).unwrap();
        assert!(txt.contains("\"close\": \"2023-11-14T"));
    }
    #[test]
    fn unreadable_journal_is_kept_aside() {
        crate::test_profile();
        let f = tmp("bad");
        std::fs::write(&f, b"{ not json").unwrap();
        let j = Journal::open(f.clone());
        assert!(!j.error.is_empty());
        assert!(!j.read_only);
    }
    #[test]
    fn r_multiple() {
        crate::test_profile();
        let mut t = Trade::blank();
        t.entry = 1.10;
        t.sl = 1.09;
        t.exit = 1.12;
        assert!((t.r_multiple() - 2.0).abs() < 1e-9);
        t.side = Side::Short;
        assert!(t.r_multiple().is_nan());
    }
}
