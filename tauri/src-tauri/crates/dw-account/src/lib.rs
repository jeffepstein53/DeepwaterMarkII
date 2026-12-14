//! Account domain (the Qt app's src/account): the trading journal, statement importers (MT4 / MT5 HTML, cTrader and
//! generic CSV), the live bridge sync (EA / cBot files), contract specifications and the statistics of the Track
//! Record page. RPC methods `account.*` (ui/api/account.ts). Also the Notes tab's notes (notes.rs, `notes.*`).
pub mod bridge;
pub mod contracts;
pub mod importers;
pub mod journal;
pub mod notes;
pub mod stats;

use chrono::{Datelike, TimeZone, Utc};
use dw_core::Registry;
use journal::{journal, Account, Side, Trade};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

fn opt(v: f64) -> Option<f64> {
    v.is_finite().then_some(v)
}
fn nan(v: Option<f64>) -> f64 {
    v.unwrap_or(f64::NAN)
}
fn ms(t: &Option<chrono::DateTime<Utc>>) -> Option<i64> {
    t.map(|t| t.timestamp_millis())
}
fn from_ms(v: Option<i64>) -> Option<chrono::DateTime<Utc>> {
    v.and_then(|m| Utc.timestamp_millis_opt(m).single())
}

/// A trade as the interface shows it (times in UTC milliseconds, NaN as null, display name and session computed).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeOut {
    pub id: String,
    pub symbol: String,
    pub display: String,
    pub tag: String,
    pub decimals: i32,
    pub side: Side,
    pub open: Option<i64>,
    pub close: Option<i64>,
    pub entry: Option<f64>,
    pub exit: Option<f64>,
    pub lots: Option<f64>,
    pub sl: Option<f64>,
    pub tp: Option<f64>,
    pub pnl: f64,
    pub commission: f64,
    pub swap: f64,
    pub net: f64,
    pub r: Option<f64>,
    pub held: Option<f64>,
    pub strategy: String,
    pub comment: String,
    pub source: String,
    pub ticket: String,
    pub session: String,
}

fn trade_out(t: &Trade) -> TradeOut {
    let sp = contracts::spec(&t.symbol);
    TradeOut {
        id: t.id.clone(),
        symbol: t.symbol.clone(),
        display: sp.display,
        tag: sp.tag,
        decimals: sp.decimals,
        side: t.side,
        open: ms(&t.open),
        close: ms(&t.close),
        entry: opt(t.entry),
        exit: opt(t.exit),
        lots: opt(t.lots),
        sl: opt(t.sl),
        tp: opt(t.tp),
        pnl: t.pnl,
        commission: t.commission,
        swap: t.swap,
        net: t.net(),
        r: opt(t.r_multiple()),
        held: opt(t.held_hours()),
        strategy: t.strategy.clone(),
        comment: t.comment.clone(),
        source: t.source.clone(),
        ticket: t.ticket.clone(),
        session: stats::session(&t.open),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountRow {
    id: String,
    name: String,
    currency: String,
    balance: f64,
    balance_by_user: bool,
    platform: String,
    broker: String,
    login: String,
    demo: bool,
    last_import: Option<i64>,
    bridge_file: String,
    trades: usize,
    current: bool,
}
fn account_row(a: &Account, cur: &str) -> AccountRow {
    AccountRow {
        id: a.id.clone(),
        name: a.name.clone(),
        currency: a.currency.clone(),
        balance: a.balance,
        balance_by_user: a.balance_by_user,
        platform: a.platform.clone(),
        broker: a.broker.clone(),
        login: a.login.clone(),
        demo: a.demo,
        last_import: ms(&a.last_import),
        bridge_file: a.bridge_file.clone(),
        trades: a.trades.len(),
        current: a.id == cur,
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ViewArgs {
    /// 0: all years.
    year: i32,
    /// Display name ("EUR/USD"); empty: all.
    instrument: String,
    /// 0 both, 1 long only, 2 short only.
    side: i32,
    strategy: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct View {
    has_account: bool,
    account: Option<AccountRow>,
    accounts: Vec<AccountRow>,
    /// Trades of the account before the filters.
    total: usize,
    trades: Vec<TradeOut>,
    stats: stats::Stats,
    instruments: Vec<String>,
    strategies: Vec<String>,
    years: Vec<i32>,
    journal_error: String,
    read_only: bool,
}

fn view(a: ViewArgs) -> View {
    let j = journal().lock();
    let accounts: Vec<AccountRow> = j.accounts.iter().map(|x| account_row(x, &j.current)).collect();
    let cur = j.current();
    let mut out = View {
        has_account: cur.is_some(),
        account: cur.map(|x| account_row(x, &j.current)),
        accounts,
        total: 0,
        trades: vec![],
        stats: stats::Stats::default(),
        instruments: vec![],
        strategies: vec![],
        years: vec![],
        journal_error: j.error.clone(),
        read_only: j.read_only,
    };
    let Some(acc) = cur else {
        out.stats = stats::compute(&[], 0.0);
        return out;
    };
    out.total = acc.trades.len();
    let mut si = BTreeSet::new();
    let mut ss = BTreeSet::new();
    let mut ys = BTreeSet::new();
    for t in &acc.trades {
        si.insert(contracts::display_symbol(&t.symbol));
        if !t.strategy.is_empty() {
            ss.insert(t.strategy.clone());
        }
        if let Some(d) = stats::local_date(&t.close) {
            ys.insert(d.year());
        }
    }
    out.instruments = si.into_iter().collect();
    out.strategies = ss.into_iter().collect();
    out.years = ys.into_iter().rev().collect();
    let year = if a.year != 0 && !out.years.contains(&a.year) { 0 } else { a.year };
    let filtered: Vec<Trade> = acc
        .trades
        .iter()
        .filter(|t| year == 0 || stats::local_date(&t.close).map(|d| d.year()) == Some(year))
        .filter(|t| a.instrument.is_empty() || contracts::display_symbol(&t.symbol) == a.instrument)
        .filter(|t| a.strategy.is_empty() || t.strategy == a.strategy)
        .filter(|t| match a.side {
            1 => t.side == Side::Long,
            2 => t.side == Side::Short,
            _ => true,
        })
        .cloned()
        .collect();
    out.stats = stats::compute(&filtered, drawdown_base(&a, &acc.trades, acc.balance, year).unwrap_or(f64::NAN));
    out.trades = filtered.iter().map(trade_out).collect();
    out
}

/// The equity the max drawdown % is measured against: the balance when the year shown began (the starting balance
/// plus the trades closed before it), all years: the starting balance. A part of the trades (one instrument, side or
/// strategy) has no equity of its own: no % (shown "—"), rather than a figure against the whole account's.
fn drawdown_base(a: &ViewArgs, trades: &[Trade], balance: f64, year: i32) -> Option<f64> {
    let part = !a.instrument.is_empty() || !a.strategy.is_empty() || matches!(a.side, 1 | 2);
    (!part).then(|| stats::balance_at_year_start(trades, balance, year))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountIn {
    #[serde(default)]
    id: String,
    name: String,
    currency: String,
    #[serde(default)]
    balance: f64,
    #[serde(default)]
    platform: String,
    #[serde(default)]
    broker: String,
    #[serde(default)]
    login: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TradeIn {
    #[serde(default)]
    id: String,
    symbol: String,
    side: Side,
    open: Option<i64>,
    close: Option<i64>,
    entry: Option<f64>,
    exit: Option<f64>,
    lots: Option<f64>,
    sl: Option<f64>,
    tp: Option<f64>,
    pnl: f64,
    #[serde(default)]
    commission: f64,
    #[serde(default)]
    swap: f64,
    #[serde(default)]
    strategy: String,
    #[serde(default)]
    comment: String,
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

// ------------------------------------------------------------------------------------------------- import
struct Pending {
    token: u64,
    res: importers::ImportResult,
}
fn pending() -> &'static Mutex<Option<Pending>> {
    static P: OnceLock<Mutex<Option<Pending>>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(None))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Preview {
    token: u64,
    ok: bool,
    error: String,
    /// The format in English; the interface translates it (context "account").
    format: String,
    count: usize,
    first: Option<i64>,
    last: Option<i64>,
    deposits: Option<f64>,
    currency: String,
    login: String,
    broker: String,
    platform: String,
    name: String,
    skipped: usize,
    warnings: Vec<String>,
    offset_min: i64,
    offset_from_user: bool,
}
fn preview(token: u64, r: &importers::ImportResult) -> Preview {
    Preview {
        token,
        ok: r.ok(),
        error: r.error.clone(),
        format: r.format.clone(),
        count: r.trades.len(),
        first: r.trades.first().and_then(|t| ms(&t.close)),
        last: r.trades.last().and_then(|t| ms(&t.close)),
        deposits: opt(r.deposits),
        currency: r.currency.clone(),
        login: r.login.clone(),
        broker: r.broker.clone(),
        platform: r.platform.clone(),
        name: r.name.clone(),
        skipped: r.skipped,
        warnings: r.warnings.clone(),
        offset_min: r.offset_min,
        offset_from_user: r.offset_from_user,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParseArgs {
    path: String,
    #[serde(default)]
    offset_min: i64,
}
/// A file the system's picker handed as a URI the app cannot open by path (Android content://, iOS security-scoped
/// URL): its bytes, read by the interface (plugin-fs), and its display name.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParseDataArgs {
    /// base64
    data: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    offset_min: i64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReoffsetArgs {
    token: u64,
    offset_min: i64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommitArgs {
    token: u64,
    /// Empty: a new account from `account`.
    #[serde(default)]
    account_id: String,
    account: Option<AccountIn>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Committed {
    account_id: String,
    added: usize,
    already: usize,
    fixed: usize,
}

#[derive(Deserialize)]
struct Folder {
    folder: String,
}
#[derive(Deserialize)]
struct Symbols {
    symbols: Vec<String>,
}

#[derive(Serialize)]
struct PickerItem {
    symbol: String,
    display: String,
    tag: String,
}

/// The risk calculator's list: FX majors in the reference's order, then the other pairs (EUR/GBP first), metals,
/// indices, energy, agriculture, crypto, stocks (the Qt app's InstrumentPicker).
fn picker_items() -> Vec<PickerItem> {
    use dw_market::instruments::{instruments, Category};
    let majors = ["EURUSD", "GBPUSD", "USDJPY", "USDCHF", "USDCAD", "AUDUSD", "NZDUSD"];
    let mut all: Vec<PickerItem> = majors.iter().map(|s| PickerItem { symbol: s.to_string(), display: contracts::spec(s).display, tag: "FX".into() }).collect();
    let mut fx = vec![];
    let mut rest: [Vec<PickerItem>; 7] = Default::default();
    for i in instruments() {
        if i.category == Category::Bond || majors.contains(&i.symbol) {
            continue;
        }
        let sp = contracts::spec(i.symbol);
        let it = PickerItem { symbol: i.symbol.to_string(), display: sp.display.clone(), tag: sp.tag.clone() };
        if i.category == Category::Forex {
            fx.push(it);
        } else {
            let k = match sp.tag.as_str() {
                "METAL" => 0,
                "IDX" => 1,
                "ENERGY" => 2,
                "AGRI" => 3,
                "CRYPTO" => 4,
                _ => 5,
            };
            rest[k].push(it);
        }
    }
    fx.sort_by(|a, b| (b.symbol == "EURGBP").cmp(&(a.symbol == "EURGBP")).then_with(|| a.display.cmp(&b.display)));
    all.extend(fx);
    for r in rest {
        all.extend(r);
    }
    for it in &mut all {
        if it.tag == "IDX" {
            it.tag = "INDEX".into();
        }
    }
    all
}

pub fn register(r: &mut Registry) {
    notes::register(r); // the Notes tab (its own folder, nothing shared with the journal)
    // local inputs, not network sources (the Sources graph draws them as such)
    r.on_start(|| {
        // loaded at launch (a load problem is ready for the first visit), off the start: the window does not wait for a
        // journal of thousands of trades to be read; a call that comes first waits for the same load (OnceLock)
        tokio::task::spawn_blocking(|| {
            let _ = journal();
        });
        bridge::start(); // live MT4/MT5/cTrader sync runs from launch, not from the first visit
    });

    r.method("account.view", |a: ViewArgs| async move { Ok(tokio::task::spawn_blocking(move || view(a)).await?) });
    r.method("account.list", |_: Value| async {
        let j = journal().lock();
        Ok(j.accounts.iter().map(|a| account_row(a, &j.current)).collect::<Vec<_>>())
    });
    r.method("account.setCurrent", |a: Id| async move {
        journal().lock().set_current(&a.id);
        Ok(())
    });
    r.method("account.add", |a: AccountIn| async move {
        let acc = Account {
            name: a.name.trim().to_string(),
            currency: a.currency.trim().to_uppercase(),
            balance: a.balance,
            balance_by_user: a.balance > 0.0,
            platform: a.platform,
            broker: a.broker,
            login: a.login,
            ..Default::default()
        };
        anyhow::ensure!(!acc.name.is_empty(), "name");
        Ok(journal().lock().add_account(acc))
    });
    r.method("account.update", |a: AccountIn| async move {
        let mut j = journal().lock();
        let Some(mut cur) = j.account(&a.id).cloned() else { return Ok(()) };
        if a.balance != cur.balance {
            cur.balance_by_user = true; // the live sync keeps the user's balance from now on (A11)
        }
        cur.name = a.name.trim().to_string();
        cur.currency = a.currency.trim().to_uppercase();
        cur.balance = a.balance;
        cur.platform = a.platform;
        j.update_account(&cur);
        Ok(())
    });
    r.method("account.remove", |a: Id| async move {
        journal().lock().remove_account(&a.id);
        Ok(())
    });
    r.method("account.addDemo", |_: Value| async { Ok(journal().lock().add_demo_account()) });
    r.method("account.trade.save", |t: TradeIn| async move {
        let mut j = journal().lock();
        let acc = j.current.clone();
        anyhow::ensure!(j.account(&acc).is_some(), "no account");
        let mut x = Trade::blank();
        if !t.id.is_empty() {
            if let Some(old) = j.account(&acc).and_then(|a| a.trades.iter().find(|o| o.id == t.id)) {
                x = old.clone();
            } else {
                anyhow::bail!("trade not found");
            }
        }
        x.symbol = t.symbol;
        x.side = t.side;
        x.open = from_ms(t.open);
        x.close = from_ms(t.close);
        x.entry = nan(t.entry);
        x.exit = nan(t.exit);
        x.lots = nan(t.lots);
        x.sl = nan(t.sl);
        x.tp = nan(t.tp);
        x.pnl = (t.pnl * 100.0).round() / 100.0;
        x.commission = t.commission;
        x.swap = t.swap;
        x.strategy = t.strategy.trim().to_string();
        x.comment = t.comment.trim().to_string();
        if t.id.is_empty() {
            x.id = journal::new_id("manual");
            x.source = "manual".into();
            j.add_trades(&acc, &[x], false, -1);
        } else {
            j.update_trade(&acc, &x);
        }
        Ok(())
    });
    r.method("account.trade.remove", |a: Id| async move {
        let mut j = journal().lock();
        let acc = j.current.clone();
        j.remove_trade(&acc, &a.id);
        Ok(())
    });
    r.method("account.strategies", |_: Value| async {
        let j = journal().lock();
        let mut s: BTreeSet<String> = ["Breakout", "Mean reversion", "News", "Reversal", "Trend following"].iter().map(|x| x.to_string()).collect();
        for a in &j.accounts {
            for t in &a.trades {
                if !t.strategy.is_empty() {
                    s.insert(t.strategy.clone());
                }
            }
        }
        Ok(s.into_iter().collect::<Vec<_>>())
    });
    r.method("account.journalError", |_: Value| async { Ok(journal().lock().error.clone()) });

    // ---- import
    r.method("account.import.parse", |a: ParseArgs| async move {
        let res = tokio::task::spawn_blocking(move || importers::import_file(std::path::Path::new(&a.path), a.offset_min)).await?;
        let token = Utc::now().timestamp_micros() as u64;
        let p = preview(token, &res);
        *pending().lock() = Some(Pending { token, res });
        Ok(p)
    });
    // the same with the file's bytes (mobile pickers give a URI, not a path: the Qt app's QFile opened it there)
    r.method("account.import.parseData", |a: ParseDataArgs| async move {
        use base64::Engine;
        let res = tokio::task::spawn_blocking(move || match base64::engine::general_purpose::STANDARD.decode(a.data.as_bytes()) {
            Ok(bytes) => importers::import_bytes(&bytes, &a.name, a.offset_min),
            Err(e) => {
                let mut r = importers::ImportResult::new();
                r.error = e.to_string();
                r
            }
        })
        .await?;
        let token = Utc::now().timestamp_micros() as u64;
        let p = preview(token, &res);
        *pending().lock() = Some(Pending { token, res });
        Ok(p)
    });
    r.method("account.import.reoffset", |a: ReoffsetArgs| async move {
        let mut g = pending().lock();
        let Some(p) = g.as_mut().filter(|p| p.token == a.token) else { anyhow::bail!("nothing to import") };
        // the file is not read again: its times only move by the change of offset (unless the file says its zone)
        if p.res.offset_from_user && a.offset_min != p.res.offset_min {
            let shift = chrono::Duration::minutes(p.res.offset_min - a.offset_min);
            for t in &mut p.res.trades {
                t.open = t.open.map(|x| x + shift);
                t.close = t.close.map(|x| x + shift);
            }
            p.res.offset_min = a.offset_min;
        }
        Ok(preview(p.token, &p.res))
    });
    r.method("account.import.commit", |a: CommitArgs| async move {
        let res = {
            let g = pending().lock();
            let Some(p) = g.as_ref().filter(|p| p.token == a.token) else { anyhow::bail!("nothing to import") };
            anyhow::ensure!(p.res.ok(), "nothing to import");
            p.res.clone()
        };
        let mut j = journal().lock();
        let mut id = a.account_id.clone();
        if id.is_empty() {
            let Some(n) = a.account else { anyhow::bail!("account") };
            let acc = Account {
                name: n.name.trim().to_string(),
                currency: n.currency.trim().to_uppercase(),
                balance: n.balance,
                balance_by_user: n.balance != if res.deposits.is_finite() { res.deposits } else { 0.0 },
                platform: if n.platform.is_empty() { if res.platform.is_empty() { "Other".into() } else { res.platform.clone() } } else { n.platform },
                login: res.login.clone(),
                broker: res.broker.clone(),
                ..Default::default()
            };
            id = j.add_account(acc);
        }
        anyhow::ensure!(j.account(&id).is_some(), "account removed");
        // the same statement imported again with a corrected offset corrects the times of the trades already there
        let (added, fixed) = j.add_trades(&id, &res.trades, true, 0);
        j.set_current(&id);
        *pending().lock() = None; // imported once: a second click finds nothing to import
        Ok(Committed { account_id: id, added, already: res.trades.len() - added, fixed })
    });

    // ---- live bridge
    r.method("account.bridge.status", |_: Value| async { Ok(bridge::status()) });
    r.method("account.bridge.setFolder", |a: Folder| async move {
        if !a.folder.is_empty() {
            journal().lock().resume_bridge_files(); // files of removed live accounts are synced again
        }
        bridge::set_folder(&a.folder);
        Ok(bridge::status())
    });
    r.method("account.bridge.export", |a: Folder| async move {
        let dir = std::path::Path::new(&a.folder).join("Deepwater bridge");
        Ok(serde_json::json!({ "dir": dir.display().to_string(), "files": bridge::export_sources(&dir) }))
    });

    // ---- contracts
    r.method("account.specs", |a: Symbols| async move {
        Ok(a.symbols.iter().map(|s| (s.clone(), contracts::spec(s))).collect::<HashMap<_, _>>())
    });
    r.method("account.pickerItems", |_: Value| async { Ok(picker_items()) });
}

/// Tests run in a test profile (settings, journal, i18n's language): never the user's files.
#[cfg(test)]
pub(crate) fn test_profile() {
    static O: std::sync::Once = std::sync::Once::new();
    O.call_once(|| {
        let d = std::env::temp_dir().join(format!("dw-account-tests-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        std::env::set_var("DW_PROFILE", &d);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_of_the_trades_has_no_drawdown_percent() {
        test_profile();
        let mut t = Trade::blank();
        t.pnl = 500.0;
        t.close = Utc.with_ymd_and_hms(2025, 6, 2, 12, 0, 0).single();
        let trades = [t];
        let args = |instrument: &str, side: i32, strategy: &str| ViewArgs { year: 0, instrument: instrument.into(), side, strategy: strategy.into() };
        assert_eq!(drawdown_base(&args("", 0, ""), &trades, 1000.0, 0), Some(1000.0));
        assert_eq!(drawdown_base(&args("", 0, ""), &trades, 1000.0, 2026), Some(1500.0), "the balance the year began with");
        assert_eq!(drawdown_base(&args("EUR/USD", 0, ""), &trades, 1000.0, 2026), None);
        assert_eq!(drawdown_base(&args("", 2, ""), &trades, 1000.0, 0), None);
        assert_eq!(drawdown_base(&args("", 0, "Breakout"), &trades, 1000.0, 0), None);
    }
}
