//! Statement importers (the Qt app's src/account/Importers). No broker password is ever needed: the user exports a file
//! from the trading platform.
//!   MT4  — Account History › Save as Detailed Report (DetailedStatement.htm)
//!   MT5  — History › Report › HTML (ReportHistory-<login>.html, UTF-16 or UTF-8)
//!   cTrader — History tab › export to CSV
//!   Generic CSV — any file with a header row (symbol, side/type, open/close time, prices, size, profit…)
//!   Deepwater bridge — the file written by the EA / cBot (dw-account/assets/bridge, live sync)
//! Statement times are in the broker's server time unless the file says otherwise; the offset moves them to UTC.
use crate::contracts::spec;
use crate::journal::{Side, Trade};
use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use dw_core::i18n::tr;
use regex::Regex;
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Debug, Default)]
pub struct ImportResult {
    /// English (translated where shown): "MT4 detailed statement", "MT5 report", "cTrader CSV", "CSV", "Deepwater bridge".
    pub format: String,
    pub trades: Vec<Trade>,
    /// Net deposits found in the file (starting balance), NaN if none.
    pub deposits: f64,
    pub currency: String,
    pub login: String,
    pub name: String,
    pub broker: String,
    pub platform: String,
    pub warnings: Vec<String>,
    /// Rows that looked like trades but could not be read.
    pub skipped: usize,
    /// Non-empty: nothing usable.
    pub error: String,
    /// Server offset applied to the times (the file's own zone wins over the user's).
    pub offset_min: i64,
    /// The times were moved by the offset the user chose (it can be changed afterwards).
    pub offset_from_user: bool,
    /// Bridge: the EA converted to UTC with a checked offset ("times=verified").
    pub times_verified: bool,
}
impl ImportResult {
    pub fn new() -> Self {
        ImportResult { deposits: f64::NAN, ..Default::default() }
    }
    pub fn ok(&self) -> bool {
        self.error.is_empty() && !self.trades.is_empty()
    }
}

fn rx(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).unwrap())
}
macro_rules! re {
    ($pat:expr) => {{
        static R: OnceLock<Regex> = OnceLock::new();
        rx(&R, $pat)
    }};
}

/// QString::simplified: trimmed, inner whitespace runs as one space.
pub fn simplified(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// "1,234,567" / "157,250": every group after the first has exactly 3 digits, the first 1 to 3 digits without a leading
// zero ("0,500" is a decimal), optional sign in front.
fn thousands_groups(s: &str, sep: char) -> bool {
    let body = s.strip_prefix(['-', '+']).unwrap_or(s);
    let g: Vec<&str> = body.split(sep).collect();
    if g.len() < 2 || g[0].is_empty() || g[0].chars().count() > 3 || g[0].starts_with('0') {
        return false;
    }
    if g.iter().any(|p| !p.chars().all(|c| c.is_ascii_digit())) {
        return false;
    }
    g[1..].iter().all(|p| p.len() == 3)
}

/// Numbers as written in statements and typed in forms ("1 234.50", "-0,500", "(12.30)", "1.234,5", "157,250"). The
/// comma rule (Qt's Importers.h): a comma and a dot together: the last is the decimal mark; several commas: thousands
/// groups when valid, else unreadable; a single comma: always the decimal mark when `decimal_comma`, else thousands only
/// when it is a valid group; `decimal_comma` and several dots forming groups ("1.234.567"): grouping.
pub fn parse_number(s: &str, decimal_comma: bool) -> f64 {
    let mut s = s.trim().to_string();
    if s.is_empty() || s == "-" || s == "—" {
        return f64::NAN;
    }
    let mut neg = false;
    if s.starts_with('(') && s.ends_with(')') && s.len() >= 2 {
        neg = true;
        s = s[1..s.len() - 1].to_string();
    }
    s = s.replace('\u{2212}', "-");
    s = re!(r"[\s\x{00A0}\x{202F}$€£¥']").replace_all(&s, "").into_owned();
    s = re!(r"(?i)(lots?|units?|usd|eur|gbp|jpy|chf|cad|aud|nzd)$").replace(&s, "").into_owned();
    let lc = s.rfind(',');
    let ld = s.rfind('.');
    match (lc, ld) {
        (Some(c), Some(d)) => {
            if c > d {
                s = s.replace('.', "").replace(',', ".");
            } else {
                s = s.replace(',', "");
            }
        }
        (Some(_), None) => {
            if s.matches(',').count() > 1 {
                if !thousands_groups(&s, ',') {
                    return f64::NAN;
                }
                s = s.replace(',', "");
            } else if !decimal_comma && thousands_groups(&s, ',') {
                s = s.replace(',', "");
            } else {
                s = s.replace(',', ".");
            }
        }
        (None, Some(_)) => {
            if decimal_comma && s.matches('.').count() > 1 && thousands_groups(&s, '.') {
                s = s.replace('.', "");
            }
        }
        _ => {}
    }
    match s.parse::<f64>() {
        Ok(v) if !s.eq_ignore_ascii_case("nan") => if neg { -v } else { v },
        _ => f64::NAN,
    }
}

fn utc(d: NaiveDate, t: NaiveTime, off_min: i64) -> Option<DateTime<Utc>> {
    Utc.from_utc_datetime(&NaiveDateTime::new(d, t)).checked_sub_signed(Duration::minutes(off_min))
}

/// A statement time: epoch seconds or ms, ISO with a zone (kept), or a local date-time moved by `off` minutes to UTC.
pub fn parse_time(input: &str, off: i64, day_first: bool) -> Option<DateTime<Utc>> {
    let mut s = input.trim().to_string();
    if s.is_empty() {
        return None;
    }
    if let Ok(epoch) = s.parse::<i64>() {
        if epoch > 100_000_000 {
            return Utc.timestamp_opt(if epoch > 100_000_000_000 { epoch / 1000 } else { epoch }, 0).single();
        }
    }
    // ISO with zone
    if s.contains('T') && (s.ends_with('Z') || re!(r"[+-]\d\d:?\d\d$").is_match(&s)) {
        if let Ok(t) = DateTime::parse_from_rfc3339(&s) {
            return Some(t.with_timezone(&Utc));
        }
        for f in ["%Y-%m-%dT%H:%M:%S%.f%z", "%Y-%m-%dT%H:%M:%S%z", "%Y-%m-%dT%H:%M%z", "%Y-%m-%dT%H:%M%:z"] {
            if let Ok(t) = DateTime::parse_from_str(&s, f) {
                return Some(t.with_timezone(&Utc));
            }
        }
    }
    s = s.replace('T', " ");
    // milliseconds, only after a time with seconds ("10:20:30.123"): "16.11.2026" and "2026.11.16" are dates
    s = re!(r"(:\d{2}:\d{2})\.\d{1,6}$").replace(&s, "$1").into_owned();
    s = re!(r"\s+").replace_all(&s, " ").into_owned();
    let ymd = re!(r"^(\d{4})[./-](\d{1,2})[./-](\d{1,2})(?: (\d{1,2}):(\d{2})(?::(\d{2}))?)?$");
    let dmy = re!(r"^(\d{1,2})[./-](\d{1,2})[./-](\d{2,4})(?: (\d{1,2}):(\d{2})(?::(\d{2}))?)?$");
    let n = |c: Option<regex::Match>| c.map(|m| m.as_str().parse::<u32>().unwrap_or(0)).unwrap_or(0);
    let (y, mo, d, h, mi, se);
    if let Some(m) = ymd.captures(&s) {
        y = n(m.get(1)) as i32;
        mo = n(m.get(2));
        d = n(m.get(3));
        h = n(m.get(4));
        mi = n(m.get(5));
        se = n(m.get(6));
    } else if let Some(m) = dmy.captures(&s) {
        let a = n(m.get(1));
        let b = n(m.get(2));
        let mut yy = n(m.get(3)) as i32;
        if yy < 100 {
            yy += 2000;
        }
        let df = if a > 12 { true } else if b > 12 { false } else { day_first };
        y = yy;
        d = if df { a } else { b };
        mo = if df { b } else { a };
        h = n(m.get(4));
        mi = n(m.get(5));
        se = n(m.get(6));
    } else {
        // "14 Oct 2026 10:20" and other English forms
        return parse_english(&s, off);
    }
    let date = NaiveDate::from_ymd_opt(y, mo, d)?;
    let time = NaiveTime::from_hms_opt(h, mi, se)?;
    utc(date, time, off)
}

fn month_of(name: &str) -> Option<u32> {
    let m = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let l = name.to_lowercase();
    // QLocale English "MMM": the three-letter names
    if l.len() != 3 {
        return None;
    }
    m.iter().position(|x| *x == l).map(|i| i as u32 + 1)
}

// "d MMM yyyy HH:mm:ss", "d MMM yyyy HH:mm", "d MMM yyyy, HH:mm", "MMM d, yyyy HH:mm:ss", "MMM d yyyy HH:mm"
fn parse_english(s: &str, off: i64) -> Option<DateTime<Utc>> {
    let build = |d: u32, mon: &str, y: i32, h: u32, mi: u32, se: u32| -> Option<DateTime<Utc>> {
        let date = NaiveDate::from_ymd_opt(y, month_of(mon)?, d)?;
        utc(date, NaiveTime::from_hms_opt(h, mi, se)?, off)
    };
    let p = |x: &str| x.parse::<u32>().ok();
    if let Some(c) = re!(r"^(\d{1,2}) ([A-Za-z]{3}) (\d{4}) (\d{2}):(\d{2}):(\d{2})$").captures(s) {
        return build(p(&c[1])?, &c[2], c[3].parse().ok()?, p(&c[4])?, p(&c[5])?, p(&c[6])?);
    }
    if let Some(c) = re!(r"^(\d{1,2}) ([A-Za-z]{3}) (\d{4}),? (\d{2}):(\d{2})$").captures(s) {
        return build(p(&c[1])?, &c[2], c[3].parse().ok()?, p(&c[4])?, p(&c[5])?, 0);
    }
    if let Some(c) = re!(r"^([A-Za-z]{3}) (\d{1,2}), (\d{4}) (\d{2}):(\d{2}):(\d{2})$").captures(s) {
        return build(p(&c[2])?, &c[1], c[3].parse().ok()?, p(&c[4])?, p(&c[5])?, p(&c[6])?);
    }
    if let Some(c) = re!(r"^([A-Za-z]{3}) (\d{1,2}) (\d{4}) (\d{2}):(\d{2})$").captures(s) {
        return build(p(&c[2])?, &c[1], c[3].parse().ok()?, p(&c[4])?, p(&c[5])?, 0);
    }
    None
}

fn decode_entities(s: &str) -> String {
    re!(r"&(#x[0-9A-Fa-f]+|#\d+|[A-Za-z]+);")
        .replace_all(s, |c: &regex::Captures| {
            let e = &c[1];
            if let Some(h) = e.strip_prefix("#x").or_else(|| e.strip_prefix("#X")) {
                return u32::from_str_radix(h, 16).ok().and_then(char::from_u32).map(|c| c.to_string()).unwrap_or_default();
            }
            if let Some(d) = e.strip_prefix('#') {
                return d.parse::<u32>().ok().and_then(char::from_u32).map(|c| c.to_string()).unwrap_or_default();
            }
            match e {
                "nbsp" => "\u{a0}".into(),
                "amp" => "&".into(),
                "lt" => "<".into(),
                "gt" => ">".into(),
                "quot" => "\"".into(),
                "apos" => "'".into(),
                "euro" => "€".into(),
                "pound" => "£".into(),
                "yen" => "¥".into(),
                "minus" => "\u{2212}".into(),
                _ => c[0].to_string(),
            }
        })
        .into_owned()
}

fn cell_text(html: &str) -> String {
    let mut h = html.to_string();
    if h.contains('<') {
        h = re!(r"(?i)<br\s*/?>").replace_all(&h, " ").into_owned();
        h = re!(r"<[^>]*>").replace_all(&h, "").into_owned();
    }
    let t = if h.contains('&') { decode_entities(&h) } else { h };
    simplified(&t.replace('\u{a0}', " "))
}

// Column roles shared by the HTML and CSV readers.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Role {
    None, Ticket, Symbol, Type, Direction, OpenTime, CloseTime, Time, Entry, Exit, Price, Lots, Units, SL, TP, Commission, Fee,
    Swap, Profit, Net, Strategy, Comment, DealCol, BalanceCol, MarketPrice,
}

fn role_of(h: &str) -> Role {
    use Role::*;
    let mut h = simplified(&h.to_lowercase().replace('_', " "));
    h = re!(r"\(.*\)").replace_all(&h, "").into_owned(); // "Opening time (UTC+0)" → "opening time"
    h = re!(r"[$€£]").replace_all(&h, "").into_owned();
    let h = h.trim();
    let r = match h {
        "ticket" | "position" | "position id" | "id" | "trade id" => Ticket,
        "order" => None,
        "deal" => DealCol,
        "symbol" | "item" | "instrument" | "pair" | "market" => Symbol,
        "type" | "side" | "opening direction" | "action" | "trade type" => Type,
        "direction" => Direction,
        "open time" | "opening time" | "open date" | "entry time" | "time open" | "opened" | "open" | "entry date" | "date open"
        | "opening date" | "date opened" => OpenTime,
        "date close" | "closing date" | "date closed" | "close time" | "closing time" | "close date" | "exit time" | "time close"
        | "closed" | "exit date" => CloseTime,
        "time" => Time,
        "entry" | "entry price" | "open price" | "opening price" | "price open" => Entry,
        "exit" | "exit price" | "close price" | "closing price" | "price close" => Exit,
        "price" => Price,
        "size" | "volume" | "lots" | "lot" | "quantity" | "closing quantity" | "qty" | "volume lots" => Lots,
        "units" | "amount" => Units,
        "s / l" | "s/l" | "sl" | "stop" | "stop loss" => SL,
        "t / p" | "t/p" | "tp" | "target" | "take profit" => TP,
        "commission" | "commissions" => Commission,
        "fee" | "fees" | "taxes" => Fee,
        "swap" | "swaps" | "rollover" => Swap,
        "profit" | "gross" | "gross profit" | "gross usd" | "p&l" | "pnl" | "p/l" | "result" => Profit,
        "net" | "net profit" | "net usd" => Net,
        "strategy" | "setup" | "tag" => Strategy,
        "comment" | "comments" | "label" => Comment,
        "balance" => BalanceCol,
        "market price" => MarketPrice,
        _ => {
            if h.starts_with("gross") {
                Profit
            } else if h.starts_with("net") {
                Net
            } else if h.starts_with("balance") {
                BalanceCol
            } else {
                None
            }
        }
    };
    r
}

#[derive(Default, Clone)]
struct Mapping {
    col: HashMap<Role, usize>,
}
impl Mapping {
    fn has(&self, r: Role) -> bool {
        self.col.contains_key(&r)
    }
    fn at(&self, r: Role) -> Option<usize> {
        self.col.get(&r).copied()
    }
}
fn map_header(cells: &[String]) -> Mapping {
    let mut m = Mapping::default();
    for (i, c) in cells.iter().enumerate() {
        let mut r = role_of(c);
        if r == Role::Time {
            r = if m.has(Role::OpenTime) { Role::CloseTime } else { Role::OpenTime }; // MT5: Time … Time
        }
        if r == Role::Price {
            r = if m.has(Role::Entry) { Role::Exit } else { Role::Entry }; // MT4/MT5: Price … Price
        }
        if r == Role::None || m.has(r) {
            continue;
        }
        m.col.insert(r, i);
    }
    m
}

// Builds a trade from one row; Err when the row is not a closed buy/sell.
fn row_to_trade(c: &[String], m: &Mapping, off: i64, day_first: bool, dec_comma: bool) -> Result<Trade, &'static str> {
    let get = |r: Role| -> String { m.at(r).and_then(|i| c.get(i)).cloned().unwrap_or_default() };
    let mut t = Trade::blank();
    let mut ty = get(Role::Type).to_lowercase();
    if ty.is_empty() && m.has(Role::Direction) {
        ty = get(Role::Direction).to_lowercase();
    }
    let ty = simplified(&ty.chars().filter(|ch| ch.is_ascii_lowercase() || *ch == ' ').collect::<String>());
    t.side = match ty.as_str() {
        "buy" | "long" | "b" => Side::Long,
        "sell" | "short" | "s" => Side::Short,
        _ => return Err("side"),
    };
    t.symbol = get(Role::Symbol).trim().to_string();
    t.open = parse_time(&get(Role::OpenTime), off, day_first);
    t.close = parse_time(&get(Role::CloseTime), off, day_first);
    t.entry = parse_number(&get(Role::Entry), dec_comma);
    t.exit = parse_number(&get(Role::Exit), dec_comma);
    {
        // "0.5", "0.5 / 0.5" (MT5), "0.5 Lots", "7 Oz" / "50 000 Units" (cTrader quantities in units)
        let lots_cell = get(Role::Lots);
        let raw = lots_cell.split('/').next().unwrap_or("").trim().to_string();
        let letters = re!(r"[A-Za-z]+");
        t.lots = parse_number(&letters.replace_all(&raw, ""), dec_comma);
        if letters.is_match(&raw) && !raw.to_lowercase().contains("lot") && t.lots.is_finite() {
            let cs = spec(&get(Role::Symbol)).contract;
            if cs > 0.0 {
                t.lots /= cs;
            }
        }
    }
    t.sl = parse_number(&get(Role::SL), dec_comma);
    if t.sl == 0.0 {
        t.sl = f64::NAN;
    }
    t.tp = parse_number(&get(Role::TP), dec_comma);
    if t.tp == 0.0 {
        t.tp = f64::NAN;
    }
    let comm = parse_number(&get(Role::Commission), dec_comma);
    let fee = parse_number(&get(Role::Fee), dec_comma);
    let swap = parse_number(&get(Role::Swap), dec_comma);
    t.commission = (if comm.is_finite() { comm } else { 0.0 }) + (if fee.is_finite() { fee } else { 0.0 });
    t.swap = if swap.is_finite() { swap } else { 0.0 };
    let mut pnl = parse_number(&get(Role::Profit), dec_comma);
    if !pnl.is_finite() && m.has(Role::Net) {
        // only a net figure: keep it whole
        pnl = parse_number(&get(Role::Net), dec_comma);
        t.commission = 0.0;
        t.swap = 0.0;
    }
    t.pnl = pnl;
    t.ticket = get(Role::Ticket).trim().to_string();
    t.strategy = get(Role::Strategy).trim().to_string();
    t.comment = get(Role::Comment).trim().to_string();
    if t.symbol.is_empty() {
        return Err("no symbol");
    }
    if t.close.is_none() {
        return Err("no close time");
    }
    if !t.pnl.is_finite() {
        return Err("no profit");
    }
    if t.open.is_none() {
        t.open = t.close;
    }
    Ok(t)
}

// Id of a trade without a ticket, from the row as written in the file (raw times, prices, size, profit): it does not
// depend on the time offset chosen at import (A7). Identical rows get an occurrence number: "csv:<hash>", "csv:<hash>-2".
fn row_key(c: &[String], m: &Mapping) -> String {
    use Role::*;
    let parts: Vec<String> = [Symbol, Type, Direction, OpenTime, CloseTime, Entry, Exit, Lots, Units, Profit, Net]
        .iter()
        .map(|r| m.at(*r).and_then(|i| c.get(i)).map(|s| s.trim().to_string()).unwrap_or_default())
        .collect();
    let h = Sha1::digest(parts.join("\u{1f}").as_bytes());
    hex::encode(h)[..16].to_string()
}
fn occurrence_id(source: &str, key: &str, seen: &mut HashMap<String, usize>) -> String {
    let n = seen.entry(key.to_string()).or_insert(0);
    *n += 1;
    if *n > 1 { format!("{source}:{key}-{n}") } else { format!("{source}:{key}") }
}

/// Bytes of a file as text: UTF-16 (with or without its mark), UTF-8, or Latin-1.
pub fn decode(data: &[u8]) -> String {
    let utf16 = data.starts_with(b"\xFF\xFE") || data.starts_with(b"\xFE\xFF") || (data.len() > 4 && data[1] == 0 && data[3] == 0);
    if utf16 {
        let be = data.starts_with(b"\xFE\xFF");
        let body = if data.starts_with(b"\xFF\xFE") || be { &data[2..] } else { data };
        let units: Vec<u16> = body.chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
        return String::from_utf16_lossy(&units);
    }
    let s = match std::str::from_utf8(data) {
        Ok(s) => s.to_string(),
        Err(_) => data.iter().map(|&b| b as char).collect(),
    };
    s.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(s)
}

// ------------------------------------------------------------------------------------------------- HTML (MT4 / MT5)
pub fn parse_html_statement(html: &str, off: i64) -> ImportResult {
    let mut r = ImportResult::new();
    let low = html.to_lowercase();
    let mt5 = low.contains("trade history report") || low.contains(">positions<") || (html.contains("Deals") && html.contains("Direction"));
    r.format = if mt5 { "MT5 report" } else { "MT4 detailed statement" }.into();
    r.platform = if mt5 { "MT5" } else { "MT4" }.into();
    let tr_re = re!(r"(?is)<tr[^>]*>(.*?)</tr>");
    let td_re = re!(r"(?is)<t([dh])([^>]*)>(.*?)</t[dh]>");
    let span_re = re!(r#"(?i)colspan\s*=\s*"?(\d+)"#);
    #[derive(PartialEq)]
    enum Mode {
        Off,
        Trades,
        Deals,
    }
    let mut mode = Mode::Off;
    let mut map = Mapping::default();
    let mut deposits = 0.0;
    let mut saw_deposit = false;
    let mut seen_rows: HashMap<String, usize> = HashMap::new();
    r.offset_min = off;
    r.offset_from_user = true;
    for row in tr_re.captures_iter(html) {
        let mut cells: Vec<String> = vec![];
        for cm in td_re.captures_iter(&row[1]) {
            let attrs = &cm[2];
            if attrs.to_lowercase().contains("hidden") {
                continue;
            }
            let text = cell_text(&cm[3]);
            let span = span_re.captures(attrs).and_then(|s| s[1].parse::<usize>().ok()).unwrap_or(1).clamp(1, 30);
            cells.push(text);
            for _ in 1..span {
                cells.push(String::new());
            }
        }
        let non_empty: Vec<&String> = cells.iter().filter(|c| !c.is_empty()).collect();
        if non_empty.is_empty() {
            continue;
        }
        let joined = non_empty.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" ");
        // account header
        if r.login.is_empty() {
            let cur5 = re!(r"\(([A-Z]{3}),");
            if let Some(m) = re!(r"Account:\s*(\d+)").captures(&joined) {
                r.login = m[1].to_string();
                if let Some(c5) = cur5.captures(&joined) {
                    r.currency = c5[1].to_string();
                }
            } else if non_empty.len() >= 2 && non_empty[0] == "Account:" {
                r.login = non_empty[1].split(' ').next().unwrap_or("").to_string();
                if let Some(c5) = cur5.captures(non_empty[1]) {
                    r.currency = c5[1].to_string();
                }
            }
            if let Some(m) = re!(r"Currency:\s*([A-Z]{3})").captures(&joined) {
                r.currency = m[1].to_string();
            }
            if let Some(m) = re!(r"Name:\s*(.+?)(?:\s+Account:|\s+Currency:|$)").captures(&joined) {
                r.name = m[1].trim().to_string();
            }
        }
        if non_empty.len() >= 2 && non_empty[0] == "Company:" {
            r.broker = non_empty[1].clone();
        }
        if non_empty.len() >= 2 && non_empty[0] == "Name:" && r.name.is_empty() {
            r.name = non_empty[1].clone();
        }
        if r.currency.is_empty() && non_empty.len() >= 2 && non_empty[0] == "Currency:" {
            r.currency = non_empty[1].clone();
        }
        // section titles
        if non_empty.len() == 1 {
            let t = non_empty[0].to_lowercase();
            if ["open trades", "working orders", "open positions", "orders", "summary", "results", "details", "closed transactions", "positions", "deals"]
                .iter()
                .any(|p| t.starts_with(p))
            {
                mode = Mode::Off;
                continue;
            }
        }
        // header rows
        let roles = cells.iter().filter(|c| role_of(c) != Role::None).count();
        if roles >= 5 {
            let m = map_header(&cells);
            if m.has(Role::DealCol) || m.has(Role::Direction) {
                map = m;
                mode = Mode::Deals;
                continue;
            }
            if m.has(Role::Profit) && m.has(Role::Symbol) && m.has(Role::CloseTime) && !m.has(Role::MarketPrice) {
                map = m;
                mode = Mode::Trades;
                continue;
            }
            mode = Mode::Off;
            continue;
        }
        // balance rows (deposits / withdrawals) in MT4 closed section and MT5 deals
        let lower_cells = cells.join("|").to_lowercase();
        let is_balance = cells.len() >= 3 && (cells[2].to_lowercase() == "balance" || cells.get(3).map(|c| c.to_lowercase() == "balance").unwrap_or(false));
        if is_balance && mode != Mode::Off {
            let mut amt = f64::NAN;
            if mode == Mode::Deals {
                if let Some(i) = map.at(Role::Profit) {
                    amt = parse_number(cells.get(i).map(|s| s.as_str()).unwrap_or(""), false);
                }
            }
            if !amt.is_finite() {
                for c in cells.iter().rev() {
                    amt = parse_number(c, false);
                    if amt.is_finite() {
                        break;
                    }
                }
            }
            if amt.is_finite() {
                deposits += amt;
                saw_deposit = true;
            }
            continue;
        }
        if mode != Mode::Trades {
            continue;
        }
        match row_to_trade(&cells, &map, off, false, false) {
            Ok(mut t) => {
                t.source = if mt5 { "mt5" } else { "mt4" }.into();
                if t.ticket.is_empty() {
                    t.id = occurrence_id(&t.source, &row_key(&cells, &map), &mut seen_rows);
                    t.legacy_id = format!("{}:{}{}", t.source, t.close.map(|c| c.timestamp()).unwrap_or(0), t.symbol); // ids before 2026-11-16
                } else {
                    t.id = format!("{}:{}", t.source, t.ticket);
                }
                r.trades.push(t);
            }
            Err(_) => {
                if (lower_cells.contains("buy") || lower_cells.contains("sell"))
                    && !lower_cells.contains("cancel")
                    && !lower_cells.contains("limit")
                    && !lower_cells.contains("stop")
                {
                    r.skipped += 1;
                }
            }
        }
    }
    if saw_deposit {
        r.deposits = deposits;
    }
    if r.trades.is_empty() {
        r.error = tr("account", "No closed trades found. Export the full history (MT4: Account History › right click › All History, then Save as Detailed Report; MT5: History › right click › Report › HTML).");
    }
    r
}

// ------------------------------------------------------------------------------------------------- CSV
fn split_csv(text: &str, sep: char) -> Vec<Vec<String>> {
    let mut rows = vec![];
    let mut cur: Vec<String> = vec![];
    let mut field = String::new();
    let mut q = false;
    let ch: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < ch.len() {
        let c = ch[i];
        if q {
            if c == '"' {
                if i + 1 < ch.len() && ch[i + 1] == '"' {
                    field.push('"');
                    i += 1;
                } else {
                    q = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' {
            q = true;
        } else if c == sep {
            cur.push(field.trim().to_string());
            field.clear();
        } else if c == '\n' || c == '\r' {
            if c == '\r' && i + 1 < ch.len() && ch[i + 1] == '\n' {
                i += 1;
            }
            cur.push(field.trim().to_string());
            field.clear();
            if !(cur.len() == 1 && cur[0].is_empty()) {
                rows.push(std::mem::take(&mut cur));
            }
            cur.clear();
        } else {
            field.push(c);
        }
        i += 1;
    }
    if !field.is_empty() || !cur.is_empty() {
        cur.push(field.trim().to_string());
        rows.push(cur);
    }
    rows
}

pub fn parse_csv(text: &str, off_in: i64) -> ImportResult {
    let mut off = off_in;
    let mut r = ImportResult::new();
    let first = text.split('\n').next().unwrap_or("");
    let mut sep = ',';
    if first.matches(';').count() > first.matches(sep).count() {
        sep = ';';
    }
    if first.matches('\t').count() > first.matches(sep).count() {
        sep = '\t';
    }
    let rows = split_csv(text, sep);
    let mut h: Option<usize> = None;
    let mut map = Mapping::default();
    for (i, row) in rows.iter().enumerate().take(15) {
        let m = map_header(row);
        if m.has(Role::Symbol) && (m.has(Role::Profit) || m.has(Role::Net)) && (m.has(Role::CloseTime) || m.has(Role::OpenTime)) {
            h = Some(i);
            map = m;
            break;
        }
    }
    let Some(h) = h else {
        r.error = tr("account", "No header row with symbol, time and profit columns.");
        return r;
    };
    let hdr = rows[h].join(" ").to_lowercase();
    let ctrader = hdr.contains("opening direction") || hdr.contains("closing quantity") || hdr.contains("opening time");
    r.format = if ctrader { "cTrader CSV" } else { "CSV" }.into();
    r.platform = if ctrader { "cTrader" } else { "" }.into();
    if !map.has(Role::CloseTime) {
        if let Some(o) = map.at(Role::OpenTime) {
            map.col.insert(Role::CloseTime, o);
        }
        r.warnings.push(tr("account", "No close time column: open time used."));
    }
    // the time zone written in the column titles wins over the one chosen by the user ("Closing time (UTC+3)")
    {
        let tc = map.at(Role::CloseTime).and_then(|i| rows[h].get(i)).cloned().unwrap_or_default();
        r.offset_from_user = true;
        if let Some(m) = re!(r"UTC\s*([+\-−])\s*(\d{1,2})(?::?(\d\d))?").captures(&tc) {
            let hh: i64 = m[2].parse().unwrap_or(0);
            let mm: i64 = m.get(3).map(|x| x.as_str().parse().unwrap_or(0)).unwrap_or(0);
            off = (hh * 60 + mm) * if &m[1] == "+" { 1 } else { -1 };
            r.offset_from_user = false;
        } else if tc.to_uppercase().contains("UTC") || tc.to_uppercase().contains("GMT") {
            off = 0;
            r.offset_from_user = false;
        }
        r.offset_min = off;
    }
    if let Some(m) = re!(r"(?:[Nn]et|[Gg]ross|[Bb]alance)\s*\(?([A-Z]{3})\)?").captures(&rows[h].join(" ")) {
        r.currency = m[1].to_string();
    }
    let col = |row: &Vec<String>, role: Role| -> String { map.at(role).and_then(|i| row.get(i)).cloned().unwrap_or_default() };
    // day/month order: a first or second date field above 12
    let mut day_first = true;
    for row in rows.iter().skip(h + 1) {
        let cell = col(row, Role::CloseTime);
        let Some(m) = re!(r"^(\d{1,2})[./-](\d{1,2})[./-]\d{2,4}").captures(&cell) else { continue };
        if m[1].parse::<u32>().unwrap_or(0) > 12 {
            day_first = true;
            break;
        }
        if m[2].parse::<u32>().unwrap_or(0) > 12 {
            day_first = false;
            break;
        }
    }
    // decimal comma or thousands comma: decided from the file's own numbers (A4)
    let mut dec_comma = sep == ';';
    {
        let (mut dec, mut grp) = (0, 0);
        let num_cell = re!(r"^[-+(]?[\d.,\s\x{00A0}\x{202F}']*\d\)?$");
        let noise = re!(r"[\s\x{00A0}\x{202F}'()+-]");
        let numeric = {
            use Role::*;
            [Entry, Exit, Lots, SL, TP, Commission, Fee, Swap, Profit, Net, BalanceCol, Units]
        };
        'outer: for row in rows.iter().skip(h + 1) {
            for ro in numeric {
                if dec + grp >= 400 {
                    break 'outer;
                }
                if map.at(ro).is_none() {
                    continue;
                }
                let v = col(row, ro);
                let v = v.trim();
                if v.is_empty() || !num_cell.is_match(v) {
                    continue;
                }
                let v = noise.replace_all(v, "").into_owned();
                match (v.rfind(','), v.rfind('.')) {
                    (Some(lc), Some(ld)) => {
                        if lc > ld { dec += 1 } else { grp += 1 }
                    }
                    (Some(_), None) => {
                        if v.matches(',').count() > 1 {
                            grp += 1
                        } else if !thousands_groups(&v, ',') {
                            dec += 1
                        }
                    }
                    (None, Some(ld)) => {
                        if v.matches('.').count() == 1 && v.len() - ld - 1 != 3 {
                            grp += 1; // "1.10250", "0.5": dot decimals
                        }
                    }
                    _ => {}
                }
            }
        }
        if dec > grp {
            dec_comma = true;
        } else if grp > dec {
            dec_comma = false;
        }
        // tab-separated, undecided: the system's convention (Qt's QLocale::system); English here
    }
    let units_col = map.has(Role::Units) && !map.has(Role::Lots);
    let mut seen_rows: HashMap<String, usize> = HashMap::new();
    let mut first_close: Option<DateTime<Utc>> = None;
    let mut first_balance = f64::NAN;
    let mut first_net = 0.0;
    for c in rows.iter().skip(h + 1) {
        if c.len() < 3 {
            continue;
        }
        let mut t = match row_to_trade(c, &map, off, day_first, dec_comma) {
            Ok(t) => t,
            Err(_) => {
                let l = c.join(" ").to_lowercase();
                if l.contains("buy") || l.contains("sell") || l.contains("long") || l.contains("short") {
                    r.skipped += 1;
                }
                continue;
            }
        };
        if units_col {
            t.lots = parse_number(&col(c, Role::Units), dec_comma) / 100000.0;
        } else if ctrader && t.lots.is_finite() && t.lots >= 1000.0 && !col(c, Role::Lots).to_lowercase().contains("lot") {
            t.lots /= 100000.0; // cTrader quantity in units
        }
        t.source = if ctrader { "ctrader" } else { "csv" }.into();
        if t.ticket.is_empty() {
            t.id = occurrence_id(&t.source, &row_key(c, &map), &mut seen_rows);
            t.legacy_id = format!("{}:{}-{}-{}-{:.2}", t.source, t.symbol, t.open.map(|x| x.timestamp()).unwrap_or(0),
                t.close.map(|x| x.timestamp()).unwrap_or(0), t.pnl); // ids before 2026-11-16
        } else {
            t.id = format!("{}:{}", t.source, t.ticket);
        }
        if map.has(Role::BalanceCol) && (first_close.is_none() || t.close < first_close) {
            let b = parse_number(&col(c, Role::BalanceCol), dec_comma);
            if b.is_finite() {
                first_close = t.close;
                first_balance = b;
                first_net = t.net();
            }
        }
        r.trades.push(t);
    }
    if first_balance.is_finite() {
        r.deposits = first_balance - first_net; // balance before the first trade
    }
    if r.trades.is_empty() {
        r.error = tr("account", "The header was read but no closed buy/sell rows were found.");
    }
    r
}

// ------------------------------------------------------------------------------------------------- bridge
// Any program able to write the watched folder can write a bridge file (A15): control and bidi-format characters are
// dropped and every field is length-limited before it is stored.
pub fn clean_field(input: &str, max_len: usize) -> String {
    let mut out = String::new();
    let mut n = 0;
    for ch in input.chars() {
        if n >= max_len {
            break;
        }
        if ch == '\u{2028}' || ch == '\u{2029}' || ch == '\t' {
            out.push(' ');
            n += 1;
            continue;
        }
        if ch.is_control() || is_format(ch) || ch == '<' || ch == '>' {
            continue;
        }
        out.push(ch);
        n += 1;
    }
    simplified(&out)
}
fn is_format(c: char) -> bool {
    matches!(c as u32, 0xAD | 0x600..=0x605 | 0x61C | 0x6DD | 0x70F | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064
        | 0x2066..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB | 0xE0001 | 0xE0020..=0xE007F)
        || (0xE000..=0xF8FF).contains(&(c as u32))
}

pub fn parse_bridge(text: &str) -> ImportResult {
    let mut r = ImportResult::new();
    r.format = "Deepwater bridge".into();
    for raw in text.split('\n') {
        let l = raw.trim();
        if l.is_empty() {
            continue;
        }
        if let Some(head) = l.strip_prefix('#') {
            for kv in head.split(';') {
                let (k, v) = match kv.split_once('=') {
                    Some((k, v)) => (k.trim().to_lowercase(), v.trim()),
                    None => (kv.trim().to_lowercase(), ""),
                };
                match k.as_str() {
                    "platform" => r.platform = clean_field(v, 16),
                    "login" => r.login = clean_field(v, 32),
                    "currency" => r.currency = clean_field(v, 8).to_uppercase(),
                    "broker" => r.broker = clean_field(v, 64),
                    "name" => r.name = clean_field(v, 64),
                    "deposits" => r.deposits = parse_number(v, false),
                    "times" => r.times_verified = v == "verified", // written by the 2026-11-16 EAs / cBot
                    _ => {}
                }
            }
            continue;
        }
        let f: Vec<&str> = l.split(';').collect();
        if f.len() < 13 || f[0] == "ticket" {
            continue;
        }
        let mut t = Trade::blank();
        t.ticket = clean_field(f[0], 32);
        t.symbol = clean_field(f[1], 32);
        let side = f[2].to_lowercase();
        if side != "buy" && side != "sell" {
            continue;
        }
        if t.ticket.is_empty() || t.symbol.is_empty() {
            r.skipped += 1;
            continue;
        }
        t.side = if side == "buy" { Side::Long } else { Side::Short };
        t.lots = parse_number(f[3], false);
        let secs = |x: &str| x.trim().parse::<i64>().unwrap_or(0);
        t.open = Utc.timestamp_opt(secs(f[4]), 0).single();
        t.entry = parse_number(f[5], false);
        t.close = Utc.timestamp_opt(secs(f[6]), 0).single();
        t.exit = parse_number(f[7], false);
        t.sl = parse_number(f[8], false);
        if t.sl == 0.0 {
            t.sl = f64::NAN;
        }
        t.tp = parse_number(f[9], false);
        if t.tp == 0.0 {
            t.tp = f64::NAN;
        }
        t.commission = parse_number(f[10], false);
        if !t.commission.is_finite() {
            t.commission = 0.0;
        }
        t.swap = parse_number(f[11], false);
        if !t.swap.is_finite() {
            t.swap = 0.0;
        }
        t.pnl = parse_number(f[12], false);
        t.comment = clean_field(&f[13..].join(","), 128); // a ';' left in a comment by another writer stays text
        if !t.pnl.is_finite() || secs(f[6]) <= 0 {
            r.skipped += 1;
            continue;
        }
        t.source = format!("bridge-{}", r.platform.to_lowercase());
        t.id = format!("{}:{}", t.source, t.ticket);
        r.trades.push(t);
    }
    r.offset_min = 0;
    r.offset_from_user = false; // UTC seconds in the file
    if r.trades.is_empty() && r.login.is_empty() {
        r.error = tr("account", "Not a Deepwater bridge file.");
    }
    r
}

// ------------------------------------------------------------------------------------------------- entry points
pub fn import_data(data: &[u8], file_name: &str, off: i64) -> ImportResult {
    let text = decode(data);
    if text.starts_with("# Deepwater bridge") {
        return parse_bridge(&text);
    }
    let lf = file_name.to_lowercase();
    let html = text.to_lowercase().contains("<table") || lf.ends_with(".htm") || lf.ends_with(".html");
    let mut r = if html { parse_html_statement(&text, off) } else { parse_csv(&text, off) };
    r.trades.sort_by(|a, b| a.close.cmp(&b.close));
    // a statement's header fields are text from the file, like a bridge file's: same cleaning
    r.login = clean_field(&r.login, 32);
    r.name = clean_field(&r.name, 64);
    r.broker = clean_field(&r.broker, 64);
    r.currency = clean_field(&r.currency, 8).to_uppercase();
    r
}

const MAX_FILE: u64 = 64 * 1024 * 1024;

/// A file's bytes and display name (a mobile picker's URI, read by the interface): import_file's checks, then
/// import_data. With no name (or no extension), an Excel (zip) or PDF file is told apart by its first bytes.
pub fn import_bytes(data: &[u8], file_name: &str, off: i64) -> ImportResult {
    let mut r = ImportResult::new();
    if data.len() as u64 > MAX_FILE {
        r.error = tr("account", "File too large (over 64 MB).");
        return r;
    }
    let lf = file_name.to_lowercase();
    if lf.ends_with(".xlsx") || lf.ends_with(".pdf") || data.starts_with(b"PK\x03\x04") || data.starts_with(b"%PDF") {
        r.error = tr("account", "Excel and PDF reports are not read: save the report as HTML (MT4/MT5) or CSV (cTrader).");
        return r;
    }
    import_data(data, file_name, off)
}

pub fn import_file(path: &std::path::Path, off: i64) -> ImportResult {
    let mut r = ImportResult::new();
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) => {
            r.error = e.to_string();
            return r;
        }
    };
    if meta.len() > MAX_FILE {
        r.error = tr("account", "File too large (over 64 MB).");
        return r;
    }
    let lp = path.to_string_lossy().to_lowercase();
    if lp.ends_with(".xlsx") || lp.ends_with(".pdf") {
        r.error = tr("account", "Excel and PDF reports are not read: save the report as HTML (MT4/MT5) or CSV (cTrader).");
        return r;
    }
    match std::fs::read(path) {
        Ok(b) => import_data(&b, &path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(), off),
        Err(e) => {
            r.error = e.to_string();
            r
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bytes_from_a_picker() {
        crate::test_profile();
        // an Excel or PDF report with no name (an Android content:// URI) is told by its first bytes
        let refused = tr("account", "Excel and PDF reports are not read: save the report as HTML (MT4/MT5) or CSV (cTrader).");
        assert_eq!(import_bytes(b"PK\x03\x04rest", "", 0).error, refused);
        assert_eq!(import_bytes(b"%PDF-1.7", "", 0).error, refused);
        assert_eq!(import_bytes(b"a,b\n", "report.xlsx", 0).error, refused);
        // the rest reads as import_data does
        let csv = b"Symbol,Direction,Opening time,Closing time,Entry price,Closing price,Quantity,Net USD\n";
        assert_eq!(import_bytes(csv, "", 0).error, import_data(csv, "", 0).error);
    }
    #[test]
    fn numbers() {
        crate::test_profile();
        assert_eq!(parse_number("1 234.50", false), 1234.5);
        assert_eq!(parse_number("-0,500", false), -0.5);
        assert_eq!(parse_number("(12.30)", false), -12.3);
        assert_eq!(parse_number("1.234,5", false), 1234.5);
        assert_eq!(parse_number("157,250", false), 157250.0);
        assert_eq!(parse_number("157,250", true), 157.25);
        assert_eq!(parse_number("1,234,567", true), 1234567.0);
        assert_eq!(parse_number("1.234.567", true), 1234567.0);
        assert_eq!(parse_number("0.5 Lots", false), 0.5);
        assert!(parse_number("1,23,4", false).is_nan());
        assert!(parse_number("—", false).is_nan());
        assert_eq!(parse_number("−3.5", false), -3.5);
    }
    #[test]
    fn times() {
        crate::test_profile();
        let t = parse_time("2026.11.16 10:20:30", 120, true).unwrap();
        assert_eq!(t.format("%Y-%m-%d %H:%M:%S").to_string(), "2026-11-16 08:20:30");
        let t = parse_time("16/11/2026 10:20", 0, true).unwrap();
        assert_eq!(t.format("%Y-%m-%d %H:%M").to_string(), "2026-11-16 10:20");
        let t = parse_time("11/16/2026 10:20", 0, true).unwrap(); // 16 > 12: month first
        assert_eq!(t.format("%m-%d").to_string(), "11-16");
        let t = parse_time("2026-11-16T10:20:00+03:00", 0, true).unwrap();
        assert_eq!(t.format("%H").to_string(), "07");
        let t = parse_time("14 Oct 2026 10:20", 60, true).unwrap();
        assert_eq!(t.format("%Y-%m-%d %H:%M").to_string(), "2026-10-14 09:20");
        assert_eq!(parse_time("1763288400", 0, true).unwrap().timestamp(), 1763288400);
        assert!(parse_time("2026-13-40", 0, true).is_none());
    }
    #[test]
    fn csv_ctrader() {
        crate::test_profile();
        let csv = "ID,Symbol,Opening direction,Opening time (UTC+3),Closing time (UTC+3),Entry price,Closing price,Closing Quantity,Net USD,Balance USD\n\
                   1001,EURUSD,Buy,16/11/2026 10:00:00,16/11/2026 12:00:00,1.08500,1.08700,\"10,000\",20.00,10020.00\n\
                   1002,GBPUSD,Sell,17/11/2026 09:00:00,17/11/2026 11:30:00,1.27000,1.27100,\"20,000\",-20.00,10000.00\n";
        let r = parse_csv(csv, 0);
        assert!(r.ok(), "{}", r.error);
        assert_eq!(r.format, "cTrader CSV");
        assert_eq!(r.trades.len(), 2);
        assert_eq!(r.offset_min, 180);
        assert!(!r.offset_from_user);
        assert_eq!(r.trades[0].lots, 0.1);
        assert_eq!(r.trades[0].close.unwrap().format("%H").to_string(), "09");
        assert_eq!(r.trades[0].id, "ctrader:1001");
        assert_eq!(r.currency, "USD");
        assert!((r.deposits - 10000.0).abs() < 1e-9);
    }
    #[test]
    fn csv_generic_without_ticket() {
        crate::test_profile();
        let csv = "symbol;type;open time;close time;open price;close price;lots;profit\n\
                   EURUSD;buy;16.11.2026 10:00;16.11.2026 12:00;1,0850;1,0870;0,5;100,00\n\
                   EURUSD;buy;16.11.2026 10:00;16.11.2026 12:00;1,0850;1,0870;0,5;100,00\n";
        let r = parse_csv(csv, 0);
        assert_eq!(r.trades.len(), 2);
        assert_eq!(r.trades[0].pnl, 100.0);
        assert_eq!(r.trades[0].entry, 1.085);
        assert!(r.trades[1].id.ends_with("-2"));
        let again = parse_csv(csv, 120);
        assert_eq!(again.trades[0].id, r.trades[0].id); // the id does not depend on the offset (A7)
    }
    #[test]
    fn html_mt4() {
        crate::test_profile();
        let html = r#"<html><body><table>
<tr><td colspan=2>Account: 123456</td><td>Name: John Doe</td><td>Currency: USD</td></tr>
<tr><td colspan=13><b>Closed Transactions:</b></td></tr>
<tr><td>Ticket</td><td>Open Time</td><td>Type</td><td>Size</td><td>Item</td><td>Price</td><td>S / L</td><td>T / P</td><td>Close Time</td><td>Price</td><td>Commission</td><td>Taxes</td><td>Swap</td><td>Profit</td></tr>
<tr><td>1</td><td>2026.11.10 10:00:00</td><td>buy</td><td>0.50</td><td>eurusd</td><td>1.08500</td><td>1.08000</td><td>0.00000</td><td>2026.11.10 14:00:00</td><td>1.09000</td><td>-3.50</td><td>0.00</td><td>-1.00</td><td>250.00</td></tr>
<tr><td>2</td><td>2026.11.09 09:00:00</td><td>balance</td><td colspan=10>Deposit</td><td>10&nbsp;000.00</td></tr>
</table></body></html>"#;
        let r = parse_html_statement(html, 120);
        assert!(r.ok(), "{}", r.error);
        assert_eq!(r.format, "MT4 detailed statement");
        assert_eq!(r.login, "123456");
        assert_eq!(r.currency, "USD");
        let t = &r.trades[0];
        assert_eq!(t.id, "mt4:1");
        assert_eq!(t.entry, 1.085);
        assert_eq!(t.exit, 1.09);
        assert!(t.tp.is_nan());
        assert_eq!(t.sl, 1.08);
        assert!((t.net() - 245.5).abs() < 1e-9);
        assert_eq!(t.close.unwrap().format("%H").to_string(), "12");
        assert_eq!(r.deposits, 10000.0);
    }
    #[test]
    fn bridge() {
        crate::test_profile();
        let txt = "# Deepwater bridge\n#platform=MT5;login=7654321;currency=eur;broker=Demo<b>Broker;deposits=5000;times=verified\nticket;symbol;side;lots;open_utc;open_price;close_utc;close_price;sl;tp;commission;swap;profit;comment\n\
                   42;EURUSD;buy;0.10;1763280000;1.08;1763283600;1.09;0;0;-0.7;0;100;hello;world\n43;EURUSD;hold;0.1;1;1;2;1;0;0;0;0;1;\n";
        let r = import_data(txt.as_bytes(), "Deepwater_MT5_7654321.csv", 0);
        assert_eq!(r.format, "Deepwater bridge");
        assert_eq!(r.platform, "MT5");
        assert_eq!(r.currency, "EUR");
        assert_eq!(r.broker, "DemobBroker");
        assert!(r.times_verified);
        assert_eq!(r.trades.len(), 1);
        assert_eq!(r.trades[0].id, "bridge-mt5:42");
        assert_eq!(r.trades[0].comment, "hello,world");
    }
    #[test]
    fn utf16() {
        crate::test_profile();
        let s = "symbol,type,close time,profit\nEURUSD,buy,2026-11-16 10:00,5\n";
        let mut b = vec![0xFF, 0xFE];
        for u in s.encode_utf16() {
            b.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode(&b), s);
    }
}
