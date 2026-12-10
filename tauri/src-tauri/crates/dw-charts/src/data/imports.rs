//! Port of lib/imports.js through src/charts/data/Imports.{h,cpp}. Your own data files, kept in <data>/charts/imports/:
//!   - Bars: an OHLCV CSV. It charts as CSV:<NAME> on its own timeframe and any longer one, and backtests like any
//!     other symbol.
//!   - Signals: a CSV of time and position (+1 long, 0 flat, -1 short). It becomes an indicator
//!     (<data>/charts/custom/signal-<name>.js), so the strategy tester and the quant checks run on your strategy.
//! Thread-safe (the parsed-file cache is guarded, and no parse holds its lock).
use super::store;
use crate::core::series;
use crate::core::types::*;
use parking_lot::Mutex;
use regex::{Regex, RegexBuilder};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

/// The JS `bad(message, status)`: an Error carrying the HTTP status the local API answers with.
#[derive(Clone, Debug)]
pub struct ImportError {
    pub message: String,
    pub status: u16,
}
impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for ImportError {}
fn bad(m: impl Into<String>, status: u16) -> ImportError {
    ImportError { message: m.into(), status }
}
pub type IResult<T> = Result<T, ImportError>;

/// paths::data("charts/imports") (JS IMPORTS_DIR)
pub fn imports_dir() -> PathBuf {
    dw_core::paths::data("charts/imports")
}
/// paths::data("charts/custom") (JS CUSTOM)
pub fn custom_dir() -> PathBuf {
    dw_core::paths::data("charts/custom")
}

/// JS String.prototype.trim (plus the BOM).
fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

/// Date.UTC(y, mo, d, hh, mi, ss) / 1000, overflowing fields carried over as JS does.
fn date_utc_sec(mut y: f64, mo: f64, d: f64, hh: f64, mi: f64, ss: f64) -> f64 {
    if (0.0..=99.0).contains(&y) {
        y += 1900.0; // Date.UTC maps two-digit years to 19xx
    }
    let ym = y * 12.0 + mo;
    let yy = (ym / 12.0).floor();
    let mm = (ym - yy * 12.0) as i64;
    let days = series::days_from_civil(yy as i64, mm + 1, 1) as f64 + (d - 1.0);
    days * 86400.0 + hh * 3600.0 + mi * 60.0 + ss
}

/// Number(s) on a string: "" → 0, hex, Infinity, else NaN
pub fn js_number(raw: &str) -> f64 {
    crate::core::backtest::number_from_string(raw)
}

/// "btc 1m (Alpaca).csv" → "BTC_1M_ALPACA": safe as a file name and as a ticker.
pub fn clean_name(raw: &str) -> IResult<String> {
    static EXT: OnceLock<Regex> = OnceLock::new();
    let ext = EXT.get_or_init(|| RegexBuilder::new(r"\.(csv|txt)\z").case_insensitive(true).build().unwrap());
    let n = ext.replace(raw, "").to_uppercase();
    let n = Regex::new("[^A-Z0-9]+").unwrap().replace_all(&n, "_").to_string();
    let n: String = n.trim_matches('_').chars().take(30).collect();
    if n.is_empty() {
        return Err(bad("Give the file a name made of letters or digits", 400));
    }
    Ok(n)
}

/// A row: its cells. A missing cell (row shorter than the header) reads as JS `undefined`.
pub type Row = Vec<String>;
pub fn rows_of(text: &str) -> IResult<Vec<Row>> {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<&str> = t.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).filter(|l| !js_trim(l).is_empty() && !l.starts_with('#')).collect();
    if lines.is_empty() {
        return Err(bad("The file is empty", 400));
    }
    // The delimiter that splits the first line into the most cells (ties: ; then , then tab), commas inside quotes not
    // counted. ; wins a tie with ,: a headerless row of decimal commas (2024-01-02;1,0850;1,0860) has as many of each.
    let count = |d: char| split_cells(lines[0], d).len() - 1;
    let mut delim = ',';
    let mut best = count(',');
    for d in [';', '\t'] {
        let n = count(d);
        if n > best || (d == ';' && n > 0 && n == best) {
            best = n;
            delim = d;
        }
    }
    Ok(lines
        .iter()
        .map(|l| {
            split_cells(l, delim)
                .into_iter()
                .map(|(c, quoted)| plain_number(&c, quoted, delim != ',').unwrap_or(c))
                .collect()
        })
        .collect())
}

/// A line's cells, trimmed, split on `delim` outside double quotes: a quoted cell may hold the delimiter ("1,234.50" in
/// a comma file), "" inside it is a quote. With each cell: whether it was quoted.
fn split_cells(line: &str, delim: char) -> Vec<(String, bool)> {
    let mut out = vec![];
    let mut rest = line;
    loop {
        let c = rest.trim_start_matches(|c: char| c != delim && (c.is_whitespace() || c == '\u{feff}'));
        if let Some(q) = c.strip_prefix('"') {
            // a quoted cell: up to the lone closing quote
            let mut cell = String::new();
            let mut it = q.char_indices().peekable();
            let mut end = None;
            while let Some((i, ch)) = it.next() {
                if ch == '"' {
                    if it.peek().map(|&(_, n)| n == '"').unwrap_or(false) {
                        it.next();
                        cell.push('"');
                        continue;
                    }
                    end = Some(i + 1);
                    break;
                }
                cell.push(ch);
            }
            let Some(end) = end else {
                // no closing quote: the rest of the line as written, split as before
                out.extend(c.split(delim).map(|x| (js_trim(x).to_string(), false)));
                return out;
            };
            let after = &q[end..];
            let (tail, next) = match after.find(delim) {
                Some(k) => (&after[..k], Some(&after[k + delim.len_utf8()..])),
                None => (after, None),
            };
            if js_trim(tail).is_empty() {
                out.push((cell, true));
            } else {
                // text after the closing quote ("b",c in a ; file): not a quoted cell, kept whole as written
                out.push((js_trim(&c[..1 + end + tail.len()]).to_string(), false));
            }
            match next {
                Some(n) => rest = n,
                None => return out,
            }
        } else {
            match c.find(delim) {
                Some(k) => {
                    out.push((js_trim(&c[..k]).to_string(), false));
                    rest = &c[k + delim.len_utf8()..];
                }
                None => {
                    out.push((js_trim(c).to_string(), false));
                    return out;
                }
            }
        }
    }
}

/// A number written with separators, as digits Number() reads (None: not one, left as it is). In a ; or tab file a
/// comma with no dot is the decimal separator (1,0850 → 1.0850; 1.234,50 → 1234.50); in a comma file only a quoted
/// cell can hold one, read as thousands when the groups are of three ("1,234.50" → 1234.50) and else as the decimal
/// separator ("1,0850"). Thousands commas before a dot go in any file. Dates (2024.01.02) and times are left alone.
fn plain_number(c: &str, quoted: bool, not_comma_file: bool) -> Option<String> {
    static DECIMAL: OnceLock<Regex> = OnceLock::new();
    static EUROPEAN: OnceLock<Regex> = OnceLock::new();
    static THOUSANDS: OnceLock<Regex> = OnceLock::new();
    if !c.contains(',') || !(quoted || not_comma_file) {
        return None;
    }
    let decimal = DECIMAL.get_or_init(|| Regex::new(r"^[+-]?\d+,\d+$").unwrap());
    let european = EUROPEAN.get_or_init(|| Regex::new(r"^[+-]?\d{1,3}(\.\d{3})+,\d+$").unwrap());
    let thousands = THOUSANDS.get_or_init(|| Regex::new(r"^[+-]?\d{1,3}(,\d{3})+(\.\d+)?$").unwrap());
    let has_dot = c.contains('.');
    if not_comma_file {
        if decimal.is_match(c) {
            return Some(c.replace(',', "."));
        }
        if european.is_match(c) {
            return Some(c.replace('.', "").replace(',', "."));
        }
        // a comma AND a dot after it: thousands (1,234.50)
        return (has_dot && thousands.is_match(c)).then(|| c.replace(',', ""));
    }
    if thousands.is_match(c) {
        return Some(c.replace(',', ""));
    }
    decimal.is_match(c).then(|| c.replace(',', "."))
}

/// Column indexes found from a header row (-1 = not found). time_of_day: MetaTrader's separate time column.
#[derive(Clone, Copy, Debug)]
pub struct Columns {
    pub time: i64,
    pub open: i64,
    pub high: i64,
    pub low: i64,
    pub close: i64,
    pub volume: i64,
    pub position: i64,
    pub symbol: i64,
    pub time_of_day: i64,
}
impl Default for Columns {
    fn default() -> Self {
        Columns { time: -1, open: -1, high: -1, low: -1, close: -1, volume: -1, position: -1, symbol: -1, time_of_day: -1 }
    }
}
pub fn columns(header: &Row) -> Columns {
    let h: Vec<String> = header.iter().map(|c| c.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect()).collect();
    let find = |names: &[&str]| -> i64 {
        for n in names {
            if let Some(i) = h.iter().position(|x| x == n) {
                return i as i64;
            }
        }
        -1
    };
    let mut col = Columns {
        time: find(&["time", "timestamp", "datetime", "date", "t", "opentime", "datetimeutc", "dateutc", "timeutc", "ts", "unix", "barstart"]),
        open: find(&["open", "o", "openprice"]),
        high: find(&["high", "h", "highprice"]),
        low: find(&["low", "l", "lowprice"]),
        close: find(&["close", "c", "closeprice", "last", "price"]),
        volume: find(&["volume", "v", "vol", "basevolume"]),
        position: find(&["position", "pos", "signal", "side", "target", "direction", "value"]),
        symbol: find(&["symbol", "ticker"]),
        time_of_day: -1,
    };
    // MetaTrader-style exports: a date column and a separate time-of-day column.
    if h.iter().any(|x| x == "date") && h.iter().any(|x| x == "time") {
        col.time = h.iter().position(|x| x == "date").unwrap() as i64;
        col.time_of_day = h.iter().position(|x| x == "time").unwrap() as i64;
    }
    col
}

/// Seconds since 1970 (UTC), NaN when unreadable. Unix seconds, ms, µs or ns; ISO 8601 with or without a zone (no zone
/// means UTC); dates with -, / or . between year, month and day.
pub fn parse_time(cell: &str, time_of_day: &str) -> f64 {
    let s = js_trim(cell);
    static UNIX: OnceLock<Regex> = OnceLock::new();
    static ISO: OnceLock<Regex> = OnceLock::new();
    if time_of_day.is_empty() && UNIX.get_or_init(|| Regex::new(r"^\d+(\.\d+)?$").unwrap()).is_match(s) {
        let n: f64 = s.parse().unwrap_or(NAN);
        if n > 1e17 {
            return (n / 1e9).floor();
        }
        if n > 1e14 {
            return (n / 1e6).floor();
        }
        if n > 1e11 {
            return (n / 1e3).floor();
        }
        if n > 1e8 {
            return n.floor();
        }
    }
    let iso = ISO.get_or_init(|| {
        RegexBuilder::new(r"^(\d{4})[-/.](\d{1,2})[-/.](\d{1,2})(?:[T ]+(\d{1,2}):(\d{2})(?::(\d{2})(?:\.\d+)?)?)?\s*(Z|[+-]\d{2}:?\d{2}|UTC)?$").case_insensitive(true).build().unwrap()
    });
    let full = if time_of_day.is_empty() { s.to_string() } else { format!("{s} {}", js_trim(time_of_day)) };
    let Some(m) = iso.captures(&full) else { return NAN };
    let g = |i: usize| m.get(i).map(|x| x.as_str().parse::<f64>().unwrap_or(0.0)).unwrap_or(0.0);
    let mut t = date_utc_sec(g(1), g(2) - 1.0, g(3), g(4), g(5), g(6));
    if let Some(z) = m.get(7) {
        let z = z.as_str();
        if !z.eq_ignore_ascii_case("Z") && !z.eq_ignore_ascii_case("UTC") {
            if let Some(o) = Regex::new(r"([+-])(\d{2}):?(\d{2})").unwrap().captures(z) {
                t -= (if &o[1] == "-" { -1.0 } else { 1.0 }) * (o[2].parse::<f64>().unwrap_or(0.0) * 3600.0 + o[3].parse::<f64>().unwrap_or(0.0) * 60.0);
            }
        }
    }
    t
}

/// 60 → "1m", 86400 → "1D", 2592000 → "1M"
pub fn tf_label(sec: i64) -> String {
    if sec % 2592000 == 0 {
        format!("{}M", sec / 2592000)
    } else if sec % 604800 == 0 {
        format!("{}W", sec / 604800)
    } else if sec % 86400 == 0 {
        format!("{}D", sec / 86400)
    } else if sec % 3600 == 0 {
        format!("{}h", sec / 3600)
    } else if sec % 60 == 0 {
        format!("{}m", sec / 60)
    } else {
        format!("{sec}s")
    }
}

const TIME_HELP: &str = "Use a time like 2026-10-14 14:30:00 (UTC), an ISO time like 2026-10-14T14:30:00Z, or Unix seconds.";
fn cell_str(row: &Row, i: i64) -> String {
    if i >= 0 && (i as usize) < row.len() {
        row[i as usize].clone()
    } else {
        "undefined".into()
    }
}
fn cell_or_empty(row: &Row, i: i64) -> String {
    if i >= 0 && (i as usize) < row.len() {
        row[i as usize].clone()
    } else {
        String::new()
    }
}
fn cell_num(row: &Row, i: i64) -> f64 {
    if i >= 0 && (i as usize) < row.len() {
        js_number(&row[i as usize])
    } else {
        NAN
    }
}

#[derive(Clone, Debug, Default)]
pub struct ParsedBars {
    pub bars: Bars,
    /// the file's own timeframe: the most common gap between bars
    pub base_seconds: i64,
    pub skipped: i64,
}
/// Bars from CSV text. Errors (400) with the row number and what to change when a row can't be read.
pub fn parse_bars(text: &str) -> IResult<ParsedBars> {
    let rows = rows_of(text)?;
    let mut col = columns(&rows[0]);
    let mut start = 1;
    if col.time < 0 || col.close < 0 {
        if is_num(parse_time(&rows[0][0], "")) && rows[0].len() >= 5 {
            col = Columns { time: 0, open: 1, high: 2, low: 3, close: 4, volume: if rows[0].len() > 5 { 5 } else { -1 }, ..Default::default() };
            start = 0;
        } else {
            return Err(bad("Couldn't find the time and close columns. Name them time, open, high, low, close and volume in the first row.", 400));
        }
    }
    let mut symbols: Vec<String> = vec![];
    let mut bars: Bars = vec![];
    let mut skipped = 0;
    for (r, row) in rows.iter().enumerate().skip(start) {
        let tod = if col.time_of_day >= 0 { cell_or_empty(row, col.time_of_day) } else { String::new() };
        let time = parse_time(&cell_str(row, col.time), &tod);
        if !is_num(time) || time.abs() > 8.64e12 {
            return Err(bad(format!("Row {}: couldn't read the time \"{}\". {TIME_HELP}", r + 1, cell_str(row, col.time).chars().take(40).collect::<String>()), 400));
        }
        let close = cell_num(row, col.close);
        let open = if col.open >= 0 { cell_num(row, col.open) } else { close };
        let high = if col.high >= 0 { cell_num(row, col.high) } else { open.max(close) };
        let low = if col.low >= 0 { cell_num(row, col.low) } else { open.min(close) };
        let close_empty = col.close >= 0 && (col.close as usize) < row.len() && row[col.close as usize].is_empty();
        if !(is_num(open) && is_num(high) && is_num(low) && is_num(close)) || close_empty {
            skipped += 1;
            continue;
        }
        if col.symbol >= 0 && (col.symbol as usize) < row.len() && !row[col.symbol as usize].is_empty() && !symbols.contains(&row[col.symbol as usize]) {
            symbols.push(row[col.symbol as usize].clone());
        }
        let mut vol = 0.0;
        if col.volume >= 0 {
            vol = cell_num(row, col.volume);
            if vol.is_nan() || vol == 0.0 {
                vol = 0.0;
            }
        }
        bars.push(Bar { time: time as i64, open, high: high.max(open).max(close), low: low.min(open).min(close), close, volume: vol });
    }
    if symbols.len() > 1 {
        return Err(bad(format!("The file has {} symbols ({}...). Import one symbol per file.", symbols.len(), symbols[..3.min(symbols.len())].join(", ")), 400));
    }
    bars.sort_by_key(|b| b.time);
    let mut out: Bars = Vec::with_capacity(bars.len());
    for b in bars {
        match out.last_mut() {
            Some(l) if l.time == b.time => *l = b,
            _ => out.push(b),
        }
    }
    if out.len() < 10 {
        return Err(bad(format!("Only {} usable bars in the file. It needs at least 10.", out.len()), 400));
    }
    // The file's own timeframe: the most common gap between bars (ascending gaps: the first with the top count wins).
    let mut gaps: BTreeMap<i64, i64> = BTreeMap::new();
    for i in 1..out.len().min(5000) {
        *gaps.entry(out[i].time - out[i - 1].time).or_default() += 1;
    }
    let (mut base, mut best) = (0, -1);
    for (g, c) in gaps {
        if c > best {
            best = c;
            base = g;
        }
    }
    Ok(ParsedBars { bars: out, base_seconds: base, skipped })
}

// ---------- the parsed-file cache ----------
const MAX_RESAMPLED: usize = 3;
struct Parsed {
    mtime: Option<std::time::SystemTime>,
    p: ParsedBars,
    error: Option<ImportError>,
    by_tf: Mutex<HashMap<String, Bars>>,
}
fn parsed() -> &'static Mutex<HashMap<String, Arc<Parsed>>> {
    static P: OnceLock<Mutex<HashMap<String, Arc<Parsed>>>> = OnceLock::new();
    P.get_or_init(Default::default)
}
fn parsing() -> &'static Mutex<HashSet<String>> {
    static P: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    P.get_or_init(Default::default)
}
fn file_of(name: &str) -> PathBuf {
    imports_dir().join(format!("{name}.csv"))
}
fn mtime_of(p: &PathBuf) -> Option<std::time::SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}
fn no_file(name: &str) -> ImportError {
    bad(format!("There's no imported file called {name}. Import it from the strategy tester's \"Your own data\" row."), 404)
}
fn load(name: &str) -> IResult<Arc<Parsed>> {
    // names are what clean_name() makes ([A-Z0-9_]): "CSV:DIR/../X" would leave imports/
    if !Regex::new("^[A-Z0-9_]{1,40}$").unwrap().is_match(name) {
        return Err(no_file(&name.chars().take(60).collect::<String>()));
    }
    let file = file_of(name);
    if !file.exists() {
        parsed().lock().remove(name); // a deleted file's bars go with it
        return Err(no_file(name));
    }
    let mtime = mtime_of(&file);
    let hit = parsed().lock().get(name).cloned();
    let hit = match hit {
        Some(h) if h.mtime == mtime => h,
        _ => {
            let text = std::fs::read(&file).map_err(|e| bad(e.to_string(), 500))?; // not cached: may be passing
            let r = parse_bars(&String::from_utf8_lossy(&text));
            let p = Arc::new(match r {
                Ok(p) => Parsed { mtime, p, error: None, by_tf: Mutex::new(HashMap::new()) },
                Err(e) => Parsed { mtime, p: ParsedBars::default(), error: Some(e), by_tf: Mutex::new(HashMap::new()) },
            });
            parsed().lock().insert(name.into(), p.clone());
            p
        }
    };
    if let Some(e) = &hit.error {
        return Err(e.clone());
    }
    Ok(hit)
}

/// One imported file as /api/imports lists it.
#[derive(Clone, Debug, Default)]
pub struct ImportSummary {
    pub name: String,
    pub symbol: String,
    pub tf: String,
    pub error: String,
    pub bars: usize,
    pub skipped: i64,
    pub from: i64,
    pub to: i64,
}
impl ImportSummary {
    /// {name, symbol, bars, tf, from, to, skipped} or {name, symbol, error}
    pub fn to_json(&self) -> Value {
        if !self.error.is_empty() {
            return json!({ "name": self.name, "symbol": self.symbol, "error": self.error });
        }
        json!({ "name": self.name, "symbol": self.symbol, "bars": self.bars, "tf": self.tf, "from": self.from, "to": self.to, "skipped": self.skipped })
    }
}
fn summary(name: &str, p: &ParsedBars) -> ImportSummary {
    ImportSummary {
        name: name.into(),
        symbol: format!("CSV:{name}"),
        bars: p.bars.len(),
        tf: tf_label(p.base_seconds),
        from: p.bars.first().map(|b| b.time).unwrap_or(0),
        to: p.bars.last().map(|b| b.time).unwrap_or(0),
        skipped: p.skipped,
        error: String::new(),
    }
}

/// Writes imports/<NAME>.csv (atomically) after checking it.
pub fn import_bars(raw_name: &str, text: &str) -> IResult<ImportSummary> {
    let name = clean_name(raw_name)?;
    let p = parse_bars(text)?; // validated before the file is touched
    let file = file_of(&name);
    dw_core::paths::write_atomic(&file, text.as_bytes()).map_err(|e| bad(e.to_string(), 500))?;
    let s = summary(&name, &p);
    parsed().lock().insert(name.clone(), Arc::new(Parsed { mtime: mtime_of(&file), p, error: None, by_tf: Mutex::new(HashMap::new()) }));
    Ok(s)
}

pub fn list_imports() -> Vec<ImportSummary> {
    let mut files: Vec<String> = std::fs::read_dir(imports_dir()).map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    files.sort(); // Node's readdir order (bytewise)
    parsed().lock().retain(|k, _| files.contains(&format!("{k}.csv")));
    files
        .iter()
        .filter_map(|f| f.strip_suffix(".csv"))
        .map(|name| match load(name) {
            Ok(p) => summary(name, &p.p),
            Err(e) => ImportSummary { name: name.into(), symbol: format!("CSV:{name}"), error: e.message, ..Default::default() },
        })
        .collect()
}
pub fn list_imports_json() -> Value {
    Value::Array(list_imports().iter().map(|s| s.to_json()).collect())
}
/// The imports already read, without reading any file here: those not read yet are read on a worker thread and listed
/// by a later call (the symbol search lists them at every keystroke, audit P8).
pub fn list_imports_ready() -> Vec<ImportSummary> {
    let mut files: Vec<String> = std::fs::read_dir(imports_dir())
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|f| f.ends_with(".csv")).collect())
        .unwrap_or_default();
    files.sort();
    let mut out = vec![];
    for f in files {
        let name = f[..f.len() - 4].to_string();
        let mtime = mtime_of(&file_of(&name));
        let hit = parsed().lock().get(&name).cloned();
        match hit {
            Some(h) if h.mtime == mtime => {
                if h.error.is_none() {
                    out.push(summary(&name, &h.p));
                }
            }
            _ => {
                let job = format!("{name}|{mtime:?}");
                if parsing().lock().insert(job.clone()) {
                    std::thread::spawn(move || {
                        let _ = load(&name);
                        parsing().lock().remove(&job);
                    });
                }
            }
        }
    }
    out
}

/// Candles of an imported file for a timeframe at or above its own; the last `limit` bars (JS slice(-limit)).
#[derive(Clone, Debug, Default)]
pub struct CsvCandles {
    pub symbol: String,
    pub tf: String,
    pub provider: String,
    pub candles: Bars,
    pub notes: Vec<String>,
}
pub fn csv_candles(name: &str, tf: &str, limit: i64) -> IResult<CsvCandles> {
    let pp = load(name)?;
    let want = series::parse_tf(tf).map_err(|e| bad(e.to_string(), 500))?.seconds as i64;
    let base = pp.p.base_seconds;
    if want < base {
        return Err(bad(format!("{name} has {} bars, so it charts at {} and longer.", tf_label(base), tf_label(base)), 400));
    }
    let cached = pp.by_tf.lock().get(tf).cloned();
    let bars = match cached {
        Some(b) if !b.is_empty() => b,
        _ => {
            let b = series::resample(&pp.p.bars, tf).unwrap_or_default();
            let mut m = pp.by_tf.lock();
            if m.len() >= MAX_RESAMPLED && !m.contains_key(tf) {
                m.clear(); // the few in use come back
            }
            m.insert(tf.into(), b.clone());
            b
        }
    };
    // JS arr.slice(-limit) (limit 0 → everything, negative → drops the first |limit|)
    let len = bars.len() as i64;
    let s = -limit;
    let start = if s < 0 { (len + s).max(0) } else { s.min(len) } as usize;
    let built = want > base;
    Ok(CsvCandles {
        symbol: format!("CSV:{name}"),
        tf: tf.into(),
        provider: format!("Your file {name}.csv"),
        candles: bars[start..].to_vec(),
        notes: vec![if built { format!("Your own bars from {name}.csv, built from its {} bars.", tf_label(base)) } else { format!("Your own bars from {name}.csv.") }],
    })
}
pub fn clear_cache() {
    parsed().lock().clear();
}

// ---------- signals ----------
#[derive(Clone, Debug, Default)]
pub struct Signals {
    pub rows: usize,
    /// [time, position], only the changes (the position holds until the next)
    pub changes: Vec<(i64, f64)>,
    pub from: i64,
    pub to: i64,
}
impl Signals {
    pub fn to_json(&self) -> Value {
        json!({ "rows": self.rows, "changes": self.changes.iter().map(|(t, p)| json!([t, jnum(*p)])).collect::<Vec<_>>(), "from": self.from, "to": self.to })
    }
}
/// Time and position per row; only the changes are kept.
pub fn parse_signals(text: &str) -> IResult<Signals> {
    let rows = rows_of(text)?;
    let mut col = columns(&rows[0]);
    let mut start = 1;
    if col.time < 0 || col.position < 0 {
        if is_num(parse_time(&rows[0][0], "")) && rows[0].len() >= 2 {
            col = Columns { time: 0, position: rows[0].len() as i64 - 1, ..Default::default() };
            start = 0;
        } else {
            return Err(bad("Couldn't find the time and position columns. Name them time and position in the first row.", 400));
        }
    }
    let mut pts: Vec<(i64, f64)> = vec![];
    for (r, row) in rows.iter().enumerate().skip(start) {
        let tod = if col.time_of_day >= 0 { cell_or_empty(row, col.time_of_day) } else { String::new() };
        let time = parse_time(&cell_str(row, col.time), &tod);
        if !is_num(time) || time.abs() > 8.64e12 {
            return Err(bad(format!("Row {}: couldn't read the time \"{}\". {TIME_HELP}", r + 1, cell_str(row, col.time).chars().take(40).collect::<String>()), 400));
        }
        let cell = js_trim(&cell_or_empty(row, col.position)).to_lowercase();
        let pos = match cell.as_str() {
            "long" | "buy" => 1.0,
            "short" | "sell" => -1.0,
            "flat" | "none" | "exit" | "close" => 0.0,
            c => js_number(c),
        };
        if !is_num(pos) || !(-1.0..=1.0).contains(&pos) {
            return Err(bad(
                format!("Row {}: the position \"{}\" isn't one of 1 (long), 0 (flat) or -1 (short).", r + 1, cell_str(row, col.position).chars().take(20).collect::<String>()),
                400,
            ));
        }
        pts.push((time as i64, pos));
    }
    pts.sort_by_key(|p| p.0);
    if pts.is_empty() {
        return Err(bad("The file has no rows", 400));
    }
    let mut s = Signals { rows: pts.len(), from: pts[0].0, to: pts.last().unwrap().0, ..Default::default() };
    for (t, p) in pts {
        if s.changes.last().map(|c| c.1 != p).unwrap_or(true) {
            s.changes.push((t, p));
        }
    }
    Ok(s)
}

/// The indicator file a signal becomes (JS source text). Each bar takes the last position set before the next bar
/// starts. file_name empty = name.
pub fn signal_indicator_source(name: &str, s: &Signals, file_name: &str) -> String {
    let t: Vec<Value> = s.changes.iter().map(|c| json!(c.0)).collect();
    let p: Vec<Value> = s.changes.iter().map(|c| jnum(c.1)).collect();
    let from = if file_name.is_empty() { name } else { file_name };
    // the name goes into a // comment of generated code: every control and line / paragraph separator character goes
    let from: String = from.chars().map(|c| if c.is_control() || c == '\u{2028}' || c == '\u{2029}' || matches!(c, '\u{200b}'..='\u{200f}' | '\u{feff}') { ' ' } else { c }).collect();
    let date = chrono::Utc::now().format("%Y-%m-%d");
    format!(
        r##"// Position signal imported from {from} on {date}.
// +1 long, 0 flat, -1 short, each holding until the next change. Import the CSV again to replace it.
const T = {};
const P = {};

export default {{
  name: {},
  overlay: false,
  inputs: [],
  outputs: [{{ key: "position", label: "Position", kind: "histogram", color: "#2962ff" }}],
  levels: [0],
  calc(bars) {{
    const position = new Array(bars.length).fill(NaN);
    const colors = new Array(bars.length).fill("#787b86");
    let k = -1;
    for (let i = 0; i < bars.length; i++) {{
      const end = i + 1 < bars.length ? bars[i + 1].time : bars[i].time + (i ? bars[i].time - bars[i - 1].time : 86400);
      while (k + 1 < T.length && T[k + 1] < end) k++;
      if (k < 0) continue;
      position[i] = P[k];
      colors[i] = P[k] > 0 ? "#089981" : P[k] < 0 ? "#f23645" : "#787b86";
    }}
    return {{ position, colors }};
  }},
}};
"##,
        store::stringify(&Value::Array(t), 0),
        store::stringify(&Value::Array(p), 0),
        store::stringify(&Value::String(format!("Signal: {name}")), 0)
    )
}

/// What server.js /api/import/signal does with the file: write custom/signal-<name lowercased>.js, remembering the
/// previous content to put back when loading it fails.
#[derive(Clone, Debug, Default)]
pub struct SignalFile {
    /// "signal-<name>.js"
    pub file: String,
    pub full: PathBuf,
    /// "custom:signal-<name>"
    pub id: String,
    pub existed: bool,
    pub before: Vec<u8>,
}
pub fn write_signal_indicator(name: &str, s: &Signals, file_name: &str) -> IResult<SignalFile> {
    let file = format!("signal-{}.js", name.to_lowercase());
    let full = custom_dir().join(&file);
    let id = format!("custom:{}", &file[..file.len() - 3]);
    let before = std::fs::read(&full).ok();
    dw_core::paths::write_atomic(&full, signal_indicator_source(name, s, file_name).as_bytes()).map_err(|e| bad(e.to_string(), 500))?;
    Ok(SignalFile { file, full, id, existed: before.is_some(), before: before.unwrap_or_default() })
}
pub fn restore_signal_indicator(f: &SignalFile) {
    if !f.existed {
        let _ = std::fs::remove_file(&f.full);
    } else {
        let _ = dw_core::paths::write_atomic(&f.full, &f.before);
    }
}
/// The /api/import/signal answer: {ok, name, id, file, rows, changes, from, to, strategy}.
pub fn signal_import_result(name: &str, f: &SignalFile, s: &Signals) -> Value {
    json!({ "ok": true, "name": name, "id": f.id, "file": f.file, "rows": s.rows, "changes": s.changes.len(), "from": s.from, "to": s.to, "strategy": signal_strategy(&f.id) })
}
/// The tester rules that trade a signal exactly: long while it's above 0, short while it's below.
pub fn signal_strategy(id: &str) -> Value {
    let rule = |op: &str| json!([{ "left": "signal", "op": op, "right": 0 }]);
    json!({ "indicators": { "signal": { "id": id } }, "entryLong": rule(">"), "exitLong": rule("<="), "entryShort": rule("<"), "exitShort": rule(">=") })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(text: &str) -> Vec<Row> {
        rows_of(text).unwrap()
    }

    #[test]
    fn quoted_cells_keep_their_delimiter_and_quotes() {
        let r = cells("time,close,note\n2024-01-02,\"1,234.50\",\"say \"\"hi\"\", then go\"\n2024-01-03, \"\" ,x\n");
        assert_eq!(r[1], vec!["2024-01-02", "1234.50", "say \"hi\", then go"]);
        assert_eq!(r[2], vec!["2024-01-03", "", "x"]);
        // thousands only inside quotes; a quoted lone decimal comma read as one
        assert_eq!(cells("a,b,c\n\"12,345,678\",\"1,0850\",\"-2,500.25\"")[1], vec!["12345678", "1.0850", "-2500.25"]);
        // no closing quote: split as written
        assert_eq!(cells("a,b\n\"1,2")[1], vec!["\"1", "2"]);
    }

    #[test]
    fn semicolon_and_tab_files_read_decimal_commas() {
        assert_eq!(cells("time;close\n2024.01.02;1,0850\n")[1], vec!["2024.01.02", "1.0850"]);
        assert_eq!(cells("time\tclose\tvol\n2024-01-02\t1.234,50\t\"1,234.5\"")[1], vec!["2024-01-02", "1234.50", "1234.5"]);
        // headerless with as many commas as semicolons: ; is the delimiter
        assert_eq!(cells("2024-01-02;1,0850;1,0860")[0], vec!["2024-01-02", "1.0850", "1.0860"]);
        // a European file of bars: every row usable (was "Only 0 usable bars")
        let mut text = String::from("time;open;high;low;close;volume\n");
        for d in 1..=12 {
            text += &format!("2024-01-{d:02};1,08{d:02};1,09{d:02};1,07{d:02};1,085{d};\"1.234,5\"\n");
        }
        let p = parse_bars(&text).unwrap();
        assert_eq!((p.bars.len(), p.skipped), (12, 0));
        assert_eq!((p.bars[0].open, p.bars[0].close, p.bars[0].volume), (1.0801, 1.0851, 1234.5));
        // a comma file of quoted prices of 1000 and more
        let mut text = String::from("time,open,high,low,close\n");
        for d in 1..=12 {
            text += &format!("2024-01-{d:02},\"1,{d:03}.5\",\"1,100.0\",\"1,000.0\",\"1,050.25\"\n");
        }
        let p = parse_bars(&text).unwrap();
        assert_eq!((p.bars.len(), p.bars[3].open, p.bars[3].close), (12, 1004.5, 1050.25));
    }
}
