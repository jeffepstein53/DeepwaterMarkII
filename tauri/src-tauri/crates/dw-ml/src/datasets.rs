//! AI › ML data sets (port of src/ml/Datasets): Deepwater's data written as CSV tables (one row per date, oldest first, a
//! "date" column), or a CSV file of the user's, copied in. Saved under <data>/ml/datasets/<id>.csv; <id>.meta.json holds
//! its title, source and description (columns, rows, period), so listing the data sets does not parse every CSV. The
//! folder is kept under DATASETS_MAX_BYTES: past it the oldest data sets are deleted after a new one is written (never
//! the one in training).
//!
//!  Prices  one market (app symbol), daily / weekly / hourly bars from Yahoo, with features computed from past bars only.
//!  Macro   one economy's monthly table (dw-economy's store); quarterly values carried forward over their months.
//!  COT     one CFTC market's weekly nets per trader category, open interest, and the continuous future's close.
//!  Csv     any CSV with a header row; a date column is found by name (date, time, datetime, timestamp).
//!  Market  Data › Technical data (dw-data): one pair and timeframe as stored, the newest `rows` closed bars, gaps, the
//!          pair's indicators and their distance to the close; with orderFlow the order flow's columns and only the bars
//!          they cover; in evaluation mode only the bars closed by the moment (id "-asof-yyyyMMddHHmm").
use crate::qtfmt::cell as num;
use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use dw_core::i18n::{tr, trf};
use dw_core::paths;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SourceKind {
    #[default]
    Prices,
    Macro,
    Cot,
    Csv,
    TechnicalData,
}

#[derive(Clone, Debug, Default)]
pub struct DatasetSpec {
    pub kind: SourceKind,
    /// Prices: symbol; Macro: iso2; Cot: market id; Csv: file path; Market: "BINANCE:BTCUSDT"
    pub key: String,
    /// Prices: "1d" "1wk" "1h"; Market: "1m" "5m" "15m" "1h" "4h" "1D" "1W"
    pub interval: String,
    /// Market: newest bars to take (0 = 200 000; at most 1 000 000)
    pub rows: i64,
    pub keep_warm: bool,
    pub order_flow: bool,
    /// Market, evaluation mode: only the bars closed by then (Unix s)
    pub as_of: i64,
}

pub const DATASETS_MAX_BYTES: u64 = 5 << 30;
pub const TECHNICAL_DATA_ROWS_DEFAULT: i64 = 200_000;
pub const TECHNICAL_DATA_ROWS_MAX: i64 = 1_000_000;

/// The page's choices of rows (50 000, 200 000, 500 000, 1 000 000): any other number goes up to the next one. 0 = default.
pub fn snap_technical_data_rows(rows: i64) -> i64 {
    if rows <= 0 {
        return TECHNICAL_DATA_ROWS_DEFAULT;
    }
    for n in [50_000, 200_000, 500_000] {
        if rows <= n {
            return n;
        }
    }
    TECHNICAL_DATA_ROWS_MAX
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dataset {
    pub id: String,
    pub path: String,
    pub title: String,
    pub source: String,
    pub error: String,
    /// header, "date" first when present
    pub columns: Vec<String>,
    /// columns that hold numbers
    pub numeric: Vec<String>,
    pub date_column: String,
    pub rows: i64,
    pub first: String,
    pub last: String,
    /// build() only: titles of the old data sets it deleted to stay under DATASETS_MAX_BYTES
    pub pruned: Vec<String>,
    /// the evaluation moment it was cut at (0: a present data set)
    pub as_of: i64,
    /// RPC only (ml.build, ml.dataset): the numeric columns that are price or volume levels (left out by default)
    pub levels: Vec<String>,
}
/// `levels` filled (for the page)
pub fn with_levels(mut d: Dataset) -> Dataset {
    d.levels = d.numeric.iter().filter(|c| is_level_column(c)).cloned().collect();
    d
}
impl Dataset {
    pub fn ok(&self) -> bool {
        self.error.is_empty() && self.rows > 0
    }
}
fn fail(e: impl Into<String>) -> Dataset {
    Dataset { error: e.into(), ..Default::default() }
}

fn t(s: &str) -> String {
    tr("ai", s)
}

pub fn datasets_dir() -> PathBuf {
    paths::data("ml/datasets")
}

/// QFileInfo::completeBaseName: the file name without its last suffix
pub fn complete_base_name(path: &str) -> String {
    let name = Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    match name.rfind('.') {
        Some(i) => name[..i].to_string(),
        None => name,
    }
}
/// file name without .csv
pub fn id_of(d: &Dataset) -> String {
    complete_base_name(&d.path)
}

fn snake(s: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| Regex::new("[^a-z0-9]+").unwrap());
    r.replace_all(&s.to_lowercase(), "_").trim_matches('_').to_string()
}

fn split_csv(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut q = false;
    let ch: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < ch.len() {
        let c = ch[i];
        if c == '"' {
            if q && i + 1 < ch.len() && ch[i + 1] == '"' {
                cur.push('"');
                i += 1;
            } else {
                q = !q;
            }
        } else if c == ',' && !q {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
        i += 1;
    }
    out.push(cur);
    out
}
/// One CSV line's cells, quotes handled, trimmed (as describe() reads them).
pub fn csv_cells(line: &str) -> Vec<String> {
    split_csv(line).into_iter().map(|x| x.trim().to_string()).collect()
}

fn utc(t: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(t, 0).single().unwrap_or_default()
}
fn day_text(t: i64, intraday: bool) -> String {
    utc(t).format(if intraday { "%Y-%m-%d %H:%M" } else { "%Y-%m-%d" }).to_string()
}

impl DatasetSpec {
    /// file name without .csv
    pub fn id(&self) -> String {
        match self.kind {
            SourceKind::Prices => format!("prices-{}-{}", snake(&self.key), self.interval),
            SourceKind::Macro => format!("macro-{}", self.key.to_lowercase()),
            SourceKind::Cot => format!("cot-{}", snake(&self.key)),
            SourceKind::TechnicalData => format!(
                "technical-data-{}-{}-{}{}{}{}",
                snake(&self.key),
                self.interval.to_lowercase(),
                snap_technical_data_rows(self.rows),
                if self.keep_warm { "-warm" } else { "" },
                if self.order_flow { "-of" } else { "" },
                if self.as_of > 0 { format!("-asof-{}", utc(self.as_of).format("%Y%m%d%H%M")) } else { String::new() }
            ),
            SourceKind::Csv => {
                use sha1::{Digest, Sha1};
                let abs = absolute(&self.key);
                let h = hex::encode(Sha1::digest(abs.as_bytes()));
                format!("csv-{}-{}", snake(&complete_base_name(&self.key)), &h[..8])
            }
        }
    }
}
fn absolute(p: &str) -> String {
    let pb = PathBuf::from(p);
    let abs = if pb.is_absolute() { pb } else { std::env::current_dir().unwrap_or_default().join(pb) };
    abs.to_string_lossy().to_string()
}

/// The evaluation moment a data set was cut at (its id's "-asof-yyyyMMddHHmm"; 0: a present data set). A path or an id.
pub fn dataset_as_of(path_or_id: &str) -> i64 {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| Regex::new(r"-asof-(\d{12})(?:\.csv)?$").unwrap());
    let name = Path::new(path_or_id).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let Some(m) = r.captures(&name) else { return 0 };
    chrono::NaiveDateTime::parse_from_str(&m[1], "%Y%m%d%H%M").map(|d| d.and_utc().timestamp()).unwrap_or(0)
}

// ------------------------------------------------------------------------------------------------ describe
/// Reads a CSV: its header, date column, rows, period and numeric columns.
pub fn describe(path: &str, title: &str, source: &str) -> Dataset {
    let mut d = Dataset { path: path.into(), title: title.into(), source: source.into(), ..Default::default() };
    let Ok(f) = std::fs::File::open(path) else { return fail(t("The file cannot be read.")) };
    use std::io::BufRead;
    let mut lines = std::io::BufReader::new(f).lines();
    let header = lines.next().and_then(|l| l.ok()).unwrap_or_default();
    d.columns = csv_cells(header.trim_end_matches('\r'));
    if d.columns.len() < 2 {
        return fail(t("The file needs a header row and at least two columns, separated by commas."));
    }
    for c in &d.columns {
        if ["date", "time", "datetime", "timestamp"].contains(&c.to_lowercase().as_str()) {
            d.date_column = c.clone();
            break;
        }
    }
    let n = d.columns.len();
    let mut numbers = vec![0i64; n];
    let mut filled = vec![0i64; n];
    let dc = d.columns.iter().position(|c| *c == d.date_column && !d.date_column.is_empty());
    for line in lines {
        let Ok(line) = line else { break };
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let cells = split_csv(line);
        d.rows += 1;
        if let Some(dc) = dc {
            if let Some(v) = cells.get(dc) {
                if d.first.is_empty() {
                    d.first = v.clone();
                }
                d.last = v.clone();
            }
        }
        for k in 0..cells.len().min(n) {
            let c = cells[k].trim();
            if c.is_empty() {
                continue;
            }
            filled[k] += 1;
            if c.parse::<f64>().is_ok() {
                numbers[k] += 1;
            }
        }
    }
    for k in 0..n {
        if Some(k) != dc && filled[k] > 0 && numbers[k] as f64 >= 0.8 * filled[k] as f64 {
            d.numeric.push(d.columns[k].clone());
        }
    }
    if d.rows == 0 {
        d.error = t("The file holds no data row.");
    } else if d.numeric.is_empty() {
        d.error = t("No column of numbers in this file.");
    }
    d.id = complete_base_name(path);
    d.as_of = dataset_as_of(path);
    d
}

fn meta_path(csv: &str) -> PathBuf {
    let p = Path::new(csv);
    p.parent().unwrap_or(Path::new("")).join(format!("{}.meta.json", complete_base_name(csv)))
}
fn mtime_ms(m: &std::fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0)
}
/// <id>.meta.json next to each data set: what the list shows, and its description with the CSV's size and date.
fn write_meta(d: &Dataset) {
    let mut o = json!({ "title": d.title, "source": d.source });
    if d.ok() {
        if let Ok(m) = std::fs::metadata(&d.path) {
            o["columns"] = json!(d.columns);
            o["numeric"] = json!(d.numeric);
            o["date_column"] = json!(d.date_column);
            o["rows"] = json!(d.rows);
            o["first"] = json!(d.first);
            o["last"] = json!(d.last);
            o["size"] = json!(m.len() as f64);
            o["mtime"] = json!(mtime_ms(&m) as f64);
        }
    }
    let text = dw_data::technicaldata::qtjson::compact(&o);
    let _ = paths::write_atomic(&meta_path(&d.path), text.as_bytes());
}
fn with_meta(path: &str) -> Dataset {
    let o: Value = std::fs::read(meta_path(path)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    let title = o["title"].as_str().map(|s| s.to_string()).unwrap_or_else(|| complete_base_name(path));
    let source = o["source"].as_str().unwrap_or("").to_string();
    if let Ok(m) = std::fs::metadata(path) {
        let size = o["size"].as_f64().unwrap_or(-1.0) as i64;
        let mt = o["mtime"].as_f64().unwrap_or(-1.0) as i64;
        if o.get("rows").is_some() && size == m.len() as i64 && mt == mtime_ms(&m) {
            let strs = |k: &str| o[k].as_array().map(|a| a.iter().map(|v| v.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
            return Dataset {
                id: complete_base_name(path),
                path: path.into(),
                title,
                source,
                columns: strs("columns"),
                numeric: strs("numeric"),
                date_column: o["date_column"].as_str().unwrap_or("").into(),
                rows: o["rows"].as_i64().unwrap_or(0),
                first: o["first"].as_str().unwrap_or("").into(),
                last: o["last"].as_str().unwrap_or("").into(),
                as_of: dataset_as_of(path),
                ..Default::default()
            };
        }
    }
    // written before the description was kept, or changed since: read once, then kept
    let d = describe(path, &title, &source);
    if d.ok() {
        write_meta(&d);
    }
    d
}

/// The CSV files of the folder, newest first (QDir::Time)
fn csv_files() -> Vec<(PathBuf, std::fs::Metadata)> {
    let mut v: Vec<(PathBuf, std::fs::Metadata)> = std::fs::read_dir(datasets_dir())
        .map(|it| {
            it.flatten()
                .filter_map(|e| {
                    let p = e.path();
                    let m = std::fs::metadata(&p).ok()?;
                    (m.is_file() && p.extension().map(|x| x == "csv").unwrap_or(false)).then_some((p, m))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.1.modified().ok().cmp(&a.1.modified().ok()));
    v
}

/// Past DATASETS_MAX_BYTES, the oldest data sets go: never `keep` (the one just written) nor the one a training reads.
fn prune_datasets(keep: &str) -> Vec<String> {
    let mut gone = vec![];
    let files = csv_files();
    let mut total: u64 = files.iter().map(|(_, m)| m.len()).sum();
    let busy = crate::runs::running_dataset();
    let keep_abs = absolute(keep);
    for (p, m) in files.iter().rev() {
        if total <= DATASETS_MAX_BYTES {
            break;
        }
        let path = p.to_string_lossy().to_string();
        let canon = p.canonicalize().map(|c| c.to_string_lossy().to_string()).unwrap_or_default();
        if absolute(&path) == keep_abs || (!busy.is_empty() && canon == busy) {
            continue;
        }
        let title = with_meta(&path).title;
        if std::fs::remove_file(p).is_err() {
            continue;
        }
        let _ = std::fs::remove_file(meta_path(&path));
        total -= m.len();
        gone.push(if title.is_empty() { complete_base_name(&path) } else { title });
    }
    gone
}

/// Every data set on disk, newest first (title and source from <id>.meta.json).
pub fn list_datasets() -> Vec<Dataset> {
    csv_files().into_iter().map(|(p, _)| with_meta(&p.to_string_lossy())).collect()
}
/// The data sets on disk (the CSV files), without reading them
pub fn dataset_count() -> usize {
    csv_files().len()
}

/// error set when there is none
pub fn dataset_by_id(id: &str) -> Dataset {
    // a file name the app made (snake() gives "_"): no "/", "\\" nor "." so nothing else is reachable
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| Regex::new("^[a-z0-9][a-z0-9_-]*$").unwrap());
    if !r.is_match(id) {
        return fail(t("Unknown data set."));
    }
    let path = datasets_dir().join(format!("{id}.csv"));
    if !path.exists() {
        return fail(t("Unknown data set."));
    }
    with_meta(&path.to_string_lossy())
}

/// The last n non-blank lines of a CSV file, its header never among them, read from the end.
pub fn last_lines(path: &str, n: usize) -> Vec<String> {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return vec![] };
    if n == 0 {
        return vec![];
    }
    const BLOCK: u64 = 64 * 1024;
    let size = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut pos = size;
    let mut buf: Vec<u8> = vec![];
    let mut out: Vec<String>;
    loop {
        let from = pos.saturating_sub(BLOCK);
        let _ = f.seek(SeekFrom::Start(from));
        let mut chunk = vec![0u8; (pos - from) as usize];
        let _ = f.read_exact(&mut chunk);
        chunk.extend_from_slice(&buf);
        buf = chunk;
        pos = from;
        let mut lines: Vec<&[u8]> = buf.split(|b| *b == b'\n').collect();
        if !lines.is_empty() {
            lines.remove(0); // cut in the middle (pos > 0), or the header (the whole file is read)
        }
        out = vec![];
        for l in lines.iter().rev() {
            if out.len() >= n {
                break;
            }
            let l = l.strip_suffix(b"\r").unwrap_or(l);
            let s = String::from_utf8_lossy(l).to_string();
            if s.trim().is_empty() {
                continue;
            }
            out.insert(0, s);
        }
        if pos == 0 || out.len() >= n {
            break;
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------ level columns
/// Columns that are price or volume levels: left out of the default features.
pub fn level_columns() -> &'static [&'static str] {
    &["open", "high", "low", "close", "volume", "futures_close", "quote_volume", "taker_buy_volume", "trades", "obv", "sma20", "sma50", "sma200", "ema20",
        "ema50", "ema200", "bb_upper", "bb_basis", "bb_lower", "vwap", "atr14", "macd", "macd_signal", "macd_hist"]
}
/// level_columns(), or a Data › Technical data pair's column that follows the scale
pub fn is_level_column(c: &str) -> bool {
    if level_columns().contains(&c) {
        return true;
    }
    use dw_data::technicaldata::{spec, store};
    let st = store();
    for m in st.pairs() {
        for col in spec::columns_of(&spec::spec_from_json(&st.pair_spec(&m))) {
            if col.name == c {
                return spec::scale_of(&col) != spec::Scale::Free;
            }
        }
    }
    false
}

// ------------------------------------------------------------------------------------------------ tables
struct Table {
    cols: Vec<String>,
    dates: Vec<String>,
    rows: Vec<Vec<f64>>,
}
fn write_table(path: &Path, t: &Table) -> Result<(), String> {
    let mut out = String::with_capacity(t.rows.len() * (t.cols.len() * 10 + 12));
    out.push_str("date,");
    out.push_str(&t.cols.join(","));
    out.push('\n');
    for (i, r) in t.rows.iter().enumerate() {
        out.push_str(&t.dates[i]);
        for v in r {
            out.push(',');
            out.push_str(&num(*v));
        }
        out.push('\n');
    }
    paths::write_atomic(path, out.as_bytes()).map_err(|e| e.to_string())
}

fn price_table(b: &[dw_market::candles::Bar], intraday: bool) -> Table {
    let mut cols: Vec<String> = ["open", "high", "low", "close", "volume", "ret_1", "ret_5", "ret_20", "vol_20", "rsi_14", "ma20_dist", "ma50_dist", "ma200_dist", "range_pct", "body_pct"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let n = b.len();
    let any_volume = b.iter().any(|x| x.v > 0.0);
    if !any_volume {
        cols.retain(|c| c != "volume");
    }
    let ma = |i: usize, len: usize| -> f64 {
        if i + 1 < len {
            return f64::NAN;
        }
        b[i + 1 - len..=i].iter().map(|x| x.c).sum::<f64>() / len as f64
    };
    let (mut avg_gain, mut avg_loss) = (f64::NAN, f64::NAN);
    let mut t = Table { cols, dates: vec![], rows: vec![] };
    for i in 0..n {
        let x = b[i];
        let mut r = vec![x.o, x.h, x.l, x.c];
        if any_volume {
            r.push(x.v);
        }
        let ret = |k: usize| if i >= k && b[i - k].c > 0.0 { (x.c / b[i - k].c - 1.0) * 100.0 } else { f64::NAN };
        r.extend([ret(1), ret(5), ret(20)]);
        let mut vol = f64::NAN;
        if i >= 20 {
            let mut m = 0.0;
            for k in i - 19..=i {
                m += (b[k].c / b[k - 1].c - 1.0) * 100.0;
            }
            m /= 20.0;
            let mut q = 0.0;
            for k in i - 19..=i {
                let d = (b[k].c / b[k - 1].c - 1.0) * 100.0 - m;
                q += d * d;
            }
            vol = (q / 19.0).sqrt();
        }
        r.push(vol);
        // RSI 14, Wilder's smoothing
        let mut rsi = f64::NAN;
        if i >= 1 {
            let ch = x.c - b[i - 1].c;
            let (g, l) = (ch.max(0.0), (-ch).max(0.0));
            if i == 14 {
                let (mut sg, mut sl) = (0.0, 0.0);
                for k in 1..=14 {
                    let c2 = b[k].c - b[k - 1].c;
                    sg += c2.max(0.0);
                    sl += (-c2).max(0.0);
                }
                avg_gain = sg / 14.0;
                avg_loss = sl / 14.0;
            } else if i > 14 {
                avg_gain = (avg_gain * 13.0 + g) / 14.0;
                avg_loss = (avg_loss * 13.0 + l) / 14.0;
            }
            if i >= 14 {
                rsi = if avg_loss == 0.0 { 100.0 } else { 100.0 - 100.0 / (1.0 + avg_gain / avg_loss) };
            }
        }
        r.push(rsi);
        for len in [20, 50, 200] {
            let m = ma(i, len);
            r.push(if m.is_finite() && m > 0.0 { (x.c / m - 1.0) * 100.0 } else { f64::NAN });
        }
        r.push(if x.c > 0.0 { (x.h - x.l) / x.c * 100.0 } else { f64::NAN });
        r.push(if x.o > 0.0 { (x.c / x.o - 1.0) * 100.0 } else { f64::NAN });
        t.rows.push(r);
        t.dates.push(day_text(x.t, intraday));
    }
    t
}

fn macro_table(iso2: &str) -> Table {
    use dw_economy::store::{self as ms, Ind};
    let cols: [(Ind, &str); 11] = [
        (Ind::PolicyRate, "policy_rate"),
        (Ind::Inflation, "inflation"),
        (Ind::CoreInflation, "core_inflation"),
        (Ind::Unemployment, "unemployment"),
        (Ind::GdpQoq, "gdp_qoq"),
        (Ind::GdpYoy, "gdp_yoy"),
        (Ind::BusinessConf, "business_confidence"),
        (Ind::ConsumerConf, "consumer_confidence"),
        (Ind::Yield10y, "yield_10y"),
        (Ind::Rate3m, "rate_3m"),
        (Ind::RetailSalesYoy, "retail_sales_yoy"),
    ];
    let mut ss = vec![];
    let mut names = vec![];
    let (mut first, mut last): (Option<NaiveDate>, Option<NaiveDate>) = (None, None);
    ms::with(false, |st| {
        for (ind, name) in cols {
            let s = st.series(iso2, ind);
            if !s.ok() || s.freq == 'A' {
                continue;
            }
            let a = s.pts[0].date.with_day(1).unwrap();
            let b = s.last().date.with_day(1).unwrap();
            if first.map(|f| a < f).unwrap_or(true) {
                first = Some(a);
            }
            if last.map(|l| b > l).unwrap_or(true) {
                last = Some(b);
            }
            ss.push(s);
            names.push(name.to_string());
        }
    });
    let mut t = Table { cols: names, dates: vec![], rows: vec![] };
    let (Some(mut first), Some(last)) = (first, last) else { return t };
    let y2000 = NaiveDate::from_ymd_opt(2000, 1, 1).unwrap();
    if first < y2000 {
        first = y2000;
    }
    let mut pos = vec![0usize; ss.len()];
    let mut m = first;
    while m <= last {
        let mut r = vec![];
        for k in 0..ss.len() {
            let p = &ss[k].pts;
            while pos[k] + 1 < p.len() && p[pos[k] + 1].date <= m {
                pos[k] += 1;
            }
            let mut v = f64::NAN;
            if p[pos[k]].date <= m {
                // carried forward only over the period it covers: one month for monthly data, three for quarterly
                let span = if ss[k].freq == 'Q' { 3 } else { 1 };
                let d = p[pos[k]].date;
                let age = (m.year() - d.year()) * 12 + m.month() as i32 - d.month() as i32;
                if age < span {
                    v = p[pos[k]].value;
                }
            }
            r.push(v);
        }
        t.rows.push(r);
        t.dates.push(m.format("%Y-%m-%d").to_string());
        m = m.checked_add_months(chrono::Months::new(1)).unwrap();
    }
    t
}

fn cot_table(h: &dw_positioning::cot::CotHistory, fut: &dw_market::candles::Series) -> Table {
    let legacy = ["commercials", "large_speculators", "total_reportable", "small_traders"];
    let mut cols = vec!["open_interest".to_string()];
    for k in 0..4 {
        if k != 2 {
            cols.push(format!("{}_net", legacy[k]));
            cols.push(format!("{}_net_pct", legacy[k]));
        }
    }
    let mut second_idx = vec![];
    for (k, name) in h.second_names.iter().enumerate() {
        if name.contains("Total") {
            continue;
        }
        second_idx.push(k);
        cols.push(format!("{}_net", snake(name)));
    }
    let fut_ok = fut.ok();
    if fut_ok {
        cols.push("futures_close".into());
    }
    let net = |c: &dw_positioning::cot::CotCategory| match (c.lng.pos, c.sht.pos) {
        (Some(l), Some(s)) => l - s,
        _ => f64::NAN,
    };
    let net_pct = |c: &dw_positioning::cot::CotCategory| match (c.lng.pos, c.sht.pos) {
        (Some(l), Some(s)) if l + s > 0.0 => (l - s) / (l + s) * 100.0,
        _ => f64::NAN,
    };
    let mut t = Table { cols, dates: vec![], rows: vec![] };
    let mut fi = 0usize;
    for w in &h.weeks {
        let mut r = vec![w.oi.unwrap_or(f64::NAN)];
        for k in 0..4 {
            if k == 2 {
                continue;
            }
            match w.legacy.get(k) {
                Some(c) => r.extend([net(c), net_pct(c)]),
                None => r.extend([f64::NAN, f64::NAN]),
            }
        }
        for &k in &second_idx {
            r.push(w.second.get(k).map(net).unwrap_or(f64::NAN));
        }
        if fut_ok {
            // close of the report day (Tuesday) or the last trading day before it: never a later price
            let cut = w.date.and_hms_opt(23, 59, 0).unwrap().and_utc().timestamp();
            while fi + 1 < fut.bars.len() && fut.bars[fi + 1].t <= cut {
                fi += 1;
            }
            r.push(if fut.bars[fi].t <= cut { fut.bars[fi].c } else { f64::NAN });
        }
        t.rows.push(r);
        t.dates.push(w.date.format("%Y-%m-%d").to_string());
    }
    t
}

/// Data › Technical data → CSV, written as it is read (a million rows would not fit in one string). Blocking.
fn market_table(spec: &DatasetSpec, path: &Path) -> Dataset {
    use dw_data::technicaldata::{dukascopy, indicators::indicator_column_names, orderflow::OrderFlowFeatures, spec as tspec, store, types};
    let mut tf = 0i32;
    for x in types::timeframes() {
        if x.name.eq_ignore_ascii_case(&spec.interval) {
            tf = x.seconds;
        }
    }
    if tf == 0 {
        return fail(t("Unknown timeframe."));
    }
    let st = store();
    let s = st.state(&spec.key, tf);
    if s.count == 0 {
        return fail(t("No bars stored yet for this market and timeframe (Data › Technical data)."));
    }
    let pair = tspec::spec_from_json(&st.pair_spec(&spec.key));
    let warm = tspec::warmup_of(&pair) as i64;
    let tfl = tf as i64;
    if !spec.keep_warm && s.last < s.first + warm * tfl {
        return fail(trf(
            "ai",
            "All %1 stored bars of this timeframe are inside the indicators' warm-up (the first %2 bars of a series, where long averages have not settled), so none is left. Pick a shorter timeframe.",
            &[&s.count.to_string(), &warm.to_string()],
        ));
    }
    let want = snap_technical_data_rows(spec.rows);
    let last_open = if spec.as_of > 0 { s.last.min(spec.as_of - tfl) } else { s.last };
    if last_open < s.first {
        return fail(t("No bar of this timeframe had closed by the evaluation moment."));
    }
    let bars = st.before(&spec.key, tf, last_open + 1, want + 1);
    let icol = tspec::columns_of(&pair);
    let ic: Vec<String> = icol.iter().map(|c| c.name.clone()).collect();
    let rel = ["sma20", "sma50", "sma200", "ema20", "ema50", "ema200", "bb_upper", "bb_lower", "vwap"];
    let per_close = ["atr14", "macd", "macd_signal", "macd_hist"];
    let legacy = indicator_column_names();
    let intraday = tf < 86400;
    let fx = dukascopy::is_forex(&spec.key);
    let mut cols: Vec<String> = if fx {
        ["open", "high", "low", "close", "volume", "ret_1", "gap_before"].iter().map(|s| s.to_string()).collect()
    } else {
        ["open", "high", "low", "close", "volume", "quote_volume", "trades", "taker_buy_volume", "taker_buy_pct", "ret_1", "gap_before"].iter().map(|s| s.to_string()).collect()
    };
    let mut ind_idx = vec![];
    for (i, c) in icol.iter().enumerate() {
        if c.applies_to(tf) {
            cols.push(ic[i].clone());
            ind_idx.push(i);
        }
    }
    let (mut rel_idx, mut pct_idx) = (vec![], vec![]);
    for r in rel {
        if let Some(k) = ic.iter().position(|c| c == r) {
            if icol[k].applies_to(tf) {
                cols.push(format!("{r}_dist"));
                rel_idx.push(k);
            }
        }
    }
    for r in per_close {
        if let Some(k) = ic.iter().position(|c| c == r) {
            cols.push(format!("{r}_pct"));
            pct_idx.push(k);
        }
    }
    for (i, c) in icol.iter().enumerate() {
        if legacy.contains(&ic[i]) || !c.applies_to(tf) || tspec::scale_of(c) != tspec::Scale::Price {
            continue;
        }
        if tspec::is_overlay(&c.id) {
            cols.push(format!("{}_dist", ic[i]));
            rel_idx.push(i);
        } else {
            cols.push(format!("{}_pct", ic[i]));
            pct_idx.push(i);
        }
    }
    let mut flow = None;
    if spec.order_flow {
        let f = OrderFlowFeatures::new(st, &spec.key, tf);
        if !f.available() {
            return fail(t("This pair records no order flow (footprint, book depth or open interest) usable on this timeframe (1m to 1D; set it in Data › Technical data › SETTINGS)."));
        }
        cols.extend(f.columns().iter().cloned());
        flow = Some(f);
    }
    let mut uncovered = 0i64;
    let tmp = path.with_extension("csv.part");
    paths::drop_link(path);
    let file = match std::fs::File::create(&tmp) {
        Ok(f) => f,
        Err(e) => return fail(e.to_string()),
    };
    let mut w = std::io::BufWriter::with_capacity(1 << 20, file);
    let _ = w.write_all(format!("date,{}\n", cols.join(",")).as_bytes());
    let warm_end = if spec.keep_warm { i64::MIN } else { s.first + warm * tfl };
    let (mut written, mut no_ind) = (0i64, 0i64);
    const CHUNK: usize = 50_000;
    let mut from = 1usize;
    let nan = f64::NAN;
    while from < bars.len() && written < want {
        let to = bars.len().min(from + CHUNK);
        let mut ind = std::collections::HashMap::new();
        for r in st.indicators(&spec.key, tf, bars[from].t, bars[to - 1].t, 0) {
            ind.insert(r.t, r);
        }
        let mut out = String::new();
        for i in from..to {
            let k = &bars[i];
            if k.t < warm_end {
                continue;
            }
            let flow_row = match flow.as_mut() {
                Some(f) => match f.row(k.t, k.c, k.v) {
                    Some(r) => Some(r),
                    None => {
                        uncovered += 1;
                        continue;
                    }
                },
                None => None,
            };
            let p = &bars[i - 1];
            out.push_str(&day_text(k.t, intraday));
            let mut push = |v: f64| {
                out.push(',');
                out.push_str(&num(v));
            };
            for v in [k.o, k.h, k.l, k.c, k.v] {
                push(v);
            }
            if !fx {
                push(k.qv);
                push(k.n as f64);
                push(k.tbv);
                push(if k.v > 0.0 { k.tbv / k.v * 100.0 } else { nan });
            }
            let next = if fx { dukascopy::next_expected(p.t, tf) } else { p.t + tfl };
            push(if p.c > 0.0 { (k.c / p.c - 1.0) * 100.0 } else { nan });
            let gap = if k.t > next { ((k.t - next) / tfl).max(1) } else { 0 };
            out.push(',');
            out.push_str(&gap.to_string());
            let r = ind.get(&k.t);
            if r.is_none() {
                no_ind += 1;
            }
            let v = |c: usize| r.and_then(|r| r.v.get(c).copied()).unwrap_or(nan);
            let mut push = |x: f64| {
                out.push(',');
                out.push_str(&num(x));
            };
            for &c in &ind_idx {
                push(v(c));
            }
            for &c in &rel_idx {
                let x = v(c);
                push(if x.is_finite() && x > 0.0 { (k.c / x - 1.0) * 100.0 } else { nan });
            }
            for &c in &pct_idx {
                push(if k.c > 0.0 { v(c) / k.c * 100.0 } else { nan });
            }
            if let Some(fr) = flow_row {
                for x in fr {
                    push(x);
                }
            }
            out.push('\n');
            written += 1;
            if written >= want {
                break;
            }
        }
        if let Err(e) = w.write_all(out.as_bytes()) {
            let _ = std::fs::remove_file(&tmp);
            return fail(e.to_string());
        }
        from += CHUNK;
    }
    if let Err(e) = w.flush() {
        let _ = std::fs::remove_file(&tmp);
        return fail(e.to_string());
    }
    drop(w);
    if let Err(e) = std::fs::rename(&tmp, path) {
        return fail(e.to_string());
    }
    let mut source = format!("{} · {}", if fx { "Dukascopy (bid)" } else { "Binance" }, t("indicators: Charts' engine"));
    if no_ind > 0 {
        source += &format!(" · {}", trf("ai", "%1 bars without indicators yet", &[&no_ind.to_string()]));
    }
    if flow.is_some() {
        if written == 0 {
            return fail(t("No bar of this timeframe is covered by the stored order flow yet (Data › Technical data)."));
        }
        source += &format!(" · {}", trf("ai", "order flow: the %1 bars it covers (%2 others left out)", &[&written.to_string(), &uncovered.to_string()]));
    }
    let title = format!(
        "{} · {}{}",
        types::binance_symbol(&spec.key),
        spec.interval,
        if spec.as_of > 0 { format!(" · as of {}", utc(spec.as_of).format("%Y-%m-%d %H:%M")) } else { String::new() }
    );
    describe(&path.to_string_lossy(), &title, &source)
}

// ------------------------------------------------------------------------------------------------ build
/// Fetches if needed, writes the CSV, describes it (and keeps the folder under its size).
pub async fn build(spec: DatasetSpec) -> Dataset {
    // one build per data set at a time: a second ask for the same one (the AI's tool detached after 25 s and called
    // again, the page building the same spec) waits for the running build and gets its answer, instead of writing the
    // same .csv.part at once
    type Running = HashMap<String, Arc<tokio::sync::OnceCell<Dataset>>>;
    static RUNNING: OnceLock<parking_lot::Mutex<Running>> = OnceLock::new();
    let id = spec.id();
    let cell = RUNNING.get_or_init(Default::default).lock().entry(id.clone()).or_default().clone();
    let d = cell.get_or_init(|| build_once(spec)).await.clone();
    {
        let mut m = RUNNING.get_or_init(Default::default).lock();
        if m.get(&id).map(|c| Arc::ptr_eq(c, &cell)).unwrap_or(false) {
            m.remove(&id); // the next ask builds again (the data may have moved on)
        }
    }
    d
}

async fn build_once(spec: DatasetSpec) -> Dataset {
    let dir = datasets_dir();
    let path = dir.join(format!("{}.csv", spec.id()));
    let d = build_inner(&spec, &path).await;
    if d.ok() {
        let keep = d.path.clone();
        tokio::task::spawn_blocking(move || {
            let mut d = d;
            write_meta(&d);
            d.pruned = prune_datasets(&keep);
            d
        })
        .await
        .unwrap_or_else(|e| fail(e.to_string()))
    } else {
        d
    }
}

/// The CSV source of ml.build is a path the webview names (the file the user chose with the CSV button, kept in the
/// settings across launches), so it is held to what that picker offers: an absolute path to a regular .csv or .txt file
/// that, links resolved, lies in none of the folders where programs keep their own files: no hidden folder (~/.ssh,
/// ~/.aws, ~/.config…), not Deepwater's data folder (its ML data sets excepted), not the system's folders, and on macOS
/// not ~/Library (iCloud Drive and the cloud storage folders excepted), on Windows not AppData (its Temp excepted),
/// ProgramData, Program Files or Windows. The path the copy is made from: the resolved one.
pub fn user_csv_path(src: &str) -> Result<PathBuf, String> {
    let p = Path::new(src);
    if src.is_empty() || !p.is_absolute() {
        return Err(t("Choose the file with the CSV button."));
    }
    let real = p.canonicalize().map_err(|_| t("The file cannot be read."))?;
    if !std::fs::metadata(&real).map(|m| m.is_file()).unwrap_or(false) {
        return Err(t("The file cannot be read."));
    }
    let ext = real.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext != "csv" && ext != "txt" {
        return Err(t("Only a .csv or .txt file can be read."));
    }
    let private = || Err(t("This file is in a system or application folder: copy it to your documents first."));
    let canon = |p: PathBuf| p.canonicalize().unwrap_or(p);
    let under = |root: &Path| real.starts_with(root);
    // a data set copied before can be chosen again: Deepwater's data folder is itself in ~/Library, AppData or ~/.local
    if under(&canon(datasets_dir())) {
        return Ok(real);
    }
    if real.components().any(|c| matches!(c, std::path::Component::Normal(n) if n.to_string_lossy().starts_with('.'))) {
        return private();
    }
    // Deepwater's own data
    if under(&canon(paths::data(""))) {
        return private();
    }
    let mut denied: Vec<PathBuf> = ["/etc", "/private/etc", "/System", "/Library", "/usr", "/bin", "/sbin", "/dev", "/proc", "/sys", "/boot", "/root"].iter().map(PathBuf::from).collect();
    let mut allowed: Vec<PathBuf> = vec![];
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        if let Some(h) = &home {
            denied.push(h.join("Library"));
            allowed.push(h.join("Library").join("Mobile Documents")); // iCloud Drive
            allowed.push(h.join("Library").join("CloudStorage")); // Dropbox, OneDrive, Google Drive…
        }
    }
    for v in ["APPDATA", "LOCALAPPDATA", "ProgramData", "ProgramFiles", "ProgramFiles(x86)", "SystemRoot"] {
        if let Some(d) = std::env::var_os(v).filter(|d| !d.is_empty()) {
            if cfg!(windows) {
                denied.push(PathBuf::from(d));
            }
        }
    }
    if cfg!(windows) {
        // the temp folder (AppData\Local\Temp: a file opened from a zip lands there), allowed as on the other systems
        allowed.push(std::env::temp_dir());
    }
    let denied = denied.into_iter().map(canon).any(|d| under(&d));
    if denied && !allowed.into_iter().map(canon).any(|a| under(&a)) {
        return private();
    }
    Ok(real)
}

async fn build_inner(spec: &DatasetSpec, path: &Path) -> Dataset {
    let path = path.to_path_buf();
    match spec.kind {
        SourceKind::TechnicalData => {
            let spec = spec.clone();
            tokio::task::spawn_blocking(move || market_table(&spec, &path)).await.unwrap_or_else(|e| fail(e.to_string()))
        }
        SourceKind::Csv => {
            let src = spec.key.clone();
            tokio::task::spawn_blocking(move || {
                let src = match user_csv_path(&src) {
                    Ok(p) => p.to_string_lossy().to_string(),
                    Err(e) => return fail(e),
                };
                let mut d = describe(&src, "", "");
                if d.ok() {
                    paths::drop_link(&path);
                    let _ = std::fs::remove_file(&path);
                    if std::fs::copy(&src, &path).is_err() {
                        return fail(t("The file could not be copied."));
                    }
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
                    }
                    // the copy holds the same bytes: its description is the source's
                    d.path = path.to_string_lossy().to_string();
                    d.id = complete_base_name(&d.path);
                    d.title = Path::new(&src).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    d.source = t("your file");
                }
                d
            })
            .await
            .unwrap_or_else(|e| fail(e.to_string()))
        }
        SourceKind::Prices => {
            let Some(ins) = dw_market::instruments::find(&spec.key) else { return fail(t("Unknown market.")) };
            let interval = if ["1d", "1wk", "1h"].contains(&spec.interval.as_str()) { spec.interval.clone() } else { "1d".into() };
            let title = format!("{} · {}", dw_market::instruments::display(&ins.symbol), interval);
            // Yahoo answers range=max with monthly bars whatever the interval: ask by dates instead (hourly: 729 days)
            let now = Utc::now().timestamp();
            let from = if interval == "1h" { now - 729 * 86400 } else { Utc.with_ymd_and_hms(1990, 1, 1, 0, 0, 0).unwrap().timestamp() };
            let s = dw_market::candles::candles_between(&ins.symbol, &interval, from, now).await;
            if !s.ok() {
                return fail(format!("{}{}", t("No price history for this market."), if s.error.is_empty() { String::new() } else { format!(" ({})", s.error) }));
            }
            let intraday = interval == "1h";
            tokio::task::spawn_blocking(move || {
                let tb = price_table(&s.bars, intraday);
                if let Err(e) = write_table(&path, &tb) {
                    return fail(e);
                }
                describe(&path.to_string_lossy(), &title, "Yahoo Finance")
            })
            .await
            .unwrap_or_else(|e| fail(e.to_string()))
        }
        SourceKind::Macro => {
            let Some(e) = dw_economy::registry::economy(&spec.key) else { return fail(t("Unknown economy.")) };
            let iso2 = e.iso2.to_string();
            let title = tr("economy", e.name);
            dw_economy::store::ensure_loaded(false);
            // wait for the data sets (a first load takes up to a minute), then write what is there
            let mut waited = 0;
            while dw_economy::store::status(false).loading && waited < 120 {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                waited += 1;
            }
            tokio::task::spawn_blocking(move || {
                let tb = macro_table(&iso2);
                if tb.rows.is_empty() {
                    return fail(t("No monthly or quarterly series for this economy."));
                }
                if let Err(e) = write_table(&path, &tb) {
                    return fail(e);
                }
                describe(&path.to_string_lossy(), &title, &format!("BIS · OECD · {}", t("central banks")))
            })
            .await
            .unwrap_or_else(|e| fail(e.to_string()))
        }
        SourceKind::Cot => {
            let Some(m) = dw_positioning::cot::market(&spec.key) else { return fail(t("Unknown COT market.")) };
            let title = format!("COT · {}", m.short_name);
            let h = dw_positioning::cot::history(m.id, true).await;
            if !h.ok() {
                return fail(format!("{}{}", t("The COT history could not be read."), if h.error.is_empty() { String::new() } else { format!(" ({})", h.error) }));
            }
            let fut = if m.futures.is_empty() {
                dw_market::candles::Series::default()
            } else {
                dw_market::candles::candles_between(m.futures, "1d", Utc.with_ymd_and_hms(1985, 1, 1, 0, 0, 0).unwrap().timestamp(), Utc::now().timestamp()).await
            };
            tokio::task::spawn_blocking(move || {
                let tb = cot_table(&h, &fut);
                if let Err(e) = write_table(&path, &tb) {
                    return fail(e);
                }
                describe(&path.to_string_lossy(), &title, &format!("CFTC{}", if fut.ok() { " · Yahoo Finance" } else { "" }))
            })
            .await
            .unwrap_or_else(|e| fail(e.to_string()))
        }
    }
}

#[cfg(test)]
pub(crate) fn price_table_for_test(b: &[dw_market::candles::Bar]) -> (Vec<String>, Vec<Vec<f64>>) {
    let t = price_table(b, false);
    (t.cols, t.rows)
}
