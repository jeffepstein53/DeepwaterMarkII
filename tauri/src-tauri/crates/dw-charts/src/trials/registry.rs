//! The trial registry (port of src/trials/Registry.{h,cpp}). Thread-safe: any thread may add or read (a connection per
//! call, under one lock).
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Trial {
    pub id: i64,
    /// Unix s
    pub at: i64,
    /// "backtest" | "ml"
    pub kind: String,
    /// "user" | "agent"
    pub origin: String,
    pub who: String,
    pub place: String,
    pub family: String,
    pub config: String,
    pub label: String,
    /// as shown ("BINANCE:BTCUSDT", "1h"; ML: the data set's title, "")
    pub market: String,
    pub timeframe: String,
    /// ML: the run id (one row per run); empty for backtests
    pub r#ref: String,
    /// the period tested (Unix s)
    pub from: i64,
    pub to: i64,
    /// returns (backtest) or test rows (ML)
    pub n: i64,
    /// per period
    pub sr: f64,
    pub skew: f64,
    pub kurt: f64,
    /// annualised Sharpe, net profit %
    pub sharpe: f64,
    pub net_pct: f64,
    /// ML: balanced_accuracy, mae, test_return, silhouette…
    pub score_key: String,
    pub score: f64,
    pub reference: f64,
    pub edge: f64,
    /// the setup itself (strategy JSON, Pine source's name, ML job)
    pub detail: Map<String, Value>,
    /// first UTC day (Unix s / 86400) of `daily`
    pub day0: i64,
    /// returns compounded per UTC day; empty for ML
    #[serde(skip)]
    pub daily: Vec<f32>,
}
impl Default for Trial {
    fn default() -> Self {
        Trial {
            id: 0,
            at: 0,
            kind: String::new(),
            origin: String::new(),
            who: String::new(),
            place: String::new(),
            family: String::new(),
            config: String::new(),
            label: String::new(),
            market: String::new(),
            timeframe: String::new(),
            r#ref: String::new(),
            from: 0,
            to: 0,
            n: 0,
            sr: f64::NAN,
            skew: 0.0,
            kurt: 3.0,
            sharpe: f64::NAN,
            net_pct: f64::NAN,
            score_key: String::new(),
            score: f64::NAN,
            reference: f64::NAN,
            edge: f64::NAN,
            detail: Map::new(),
            day0: 0,
            daily: vec![],
        }
    }
}

fn lock() -> &'static Mutex<()> {
    static L: OnceLock<Mutex<()>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(()))
}

const COLUMNS: &str = "id, at, kind, origin, who, place, family, config, label, market, timeframe, ref, period_from, period_to, n, sr, skew, kurt, sharpe, net_pct, score_key, score, reference, edge, detail, day0";

fn real(v: f64) -> Option<f64> {
    v.is_finite().then_some(v)
}

fn row_of(r: &rusqlite::Row) -> rusqlite::Result<Trial> {
    let f = |i: usize, d: f64| -> rusqlite::Result<f64> { Ok(r.get::<_, Option<f64>>(i)?.unwrap_or(d)) };
    Ok(Trial {
        id: r.get(0)?,
        at: r.get(1)?,
        kind: r.get(2)?,
        origin: r.get(3)?,
        who: r.get(4)?,
        place: r.get(5)?,
        family: r.get(6)?,
        config: r.get(7)?,
        label: r.get(8)?,
        market: r.get(9)?,
        timeframe: r.get(10)?,
        r#ref: r.get(11)?,
        from: r.get::<_, Option<i64>>(12)?.unwrap_or(0),
        to: r.get::<_, Option<i64>>(13)?.unwrap_or(0),
        n: r.get::<_, Option<i64>>(14)?.unwrap_or(0),
        sr: f(15, f64::NAN)?,
        skew: f(16, 0.0)?,
        kurt: f(17, 3.0)?,
        sharpe: f(18, f64::NAN)?,
        net_pct: f(19, f64::NAN)?,
        score_key: r.get(20)?,
        score: f(21, f64::NAN)?,
        reference: f(22, f64::NAN)?,
        edge: f(23, f64::NAN)?,
        detail: serde_json::from_str::<Value>(&r.get::<_, String>(24)?).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default(),
        day0: r.get(25)?,
        daily: vec![],
    })
}

/// Qt's qCompress layout: 4 bytes of the uncompressed size (big endian), then a zlib stream.
fn pack_daily(d: &[f32]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(d.len() * 4);
    for x in d {
        raw.extend_from_slice(&x.to_le_bytes());
    }
    let mut out = (raw.len() as u32).to_be_bytes().to_vec();
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(9));
    let _ = z.write_all(&raw);
    out.extend(z.finish().unwrap_or_default());
    out
}
fn unpack_daily(blob: &[u8]) -> Vec<f32> {
    if blob.len() < 4 {
        return vec![];
    }
    let mut raw = vec![];
    if flate2::read::ZlibDecoder::new(&blob[4..]).read_to_end(&mut raw).is_err() {
        return vec![];
    }
    raw.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

#[derive(Clone, Debug, Serialize)]
pub struct Family {
    pub family: String,
    pub market: String,
    pub timeframe: String,
    pub configs: i64,
    pub last: i64,
}

pub struct Registry {
    path: PathBuf,
    ok: bool,
}

impl Registry {
    /// <data>/trials/trials.sqlite
    pub fn instance() -> &'static Registry {
        static R: OnceLock<Registry> = OnceLock::new();
        R.get_or_init(|| Registry::new(&dw_core::paths::data("trials").join("trials.sqlite")))
    }
    /// tests: another file
    pub fn new(path: &Path) -> Registry {
        if let Some(p) = path.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        let _g = lock().lock();
        let mut r = Registry { path: path.to_path_buf(), ok: false };
        let Some(c) = r.conn() else { return r };
        let schema = [
            "CREATE TABLE IF NOT EXISTS trials (id INTEGER PRIMARY KEY, at INTEGER NOT NULL, kind TEXT NOT NULL, origin TEXT NOT NULL, \
             who TEXT NOT NULL DEFAULT '', place TEXT NOT NULL DEFAULT '', family TEXT NOT NULL, config TEXT NOT NULL, \
             label TEXT NOT NULL DEFAULT '', market TEXT NOT NULL DEFAULT '', timeframe TEXT NOT NULL DEFAULT '', \
             ref TEXT NOT NULL DEFAULT '', period_from INTEGER, period_to INTEGER, n INTEGER, sr REAL, skew REAL, kurt REAL, \
             sharpe REAL, net_pct REAL, score_key TEXT NOT NULL DEFAULT '', score REAL, reference REAL, edge REAL, \
             detail TEXT NOT NULL DEFAULT '{}', day0 INTEGER NOT NULL DEFAULT 0, daily BLOB)",
            "CREATE INDEX IF NOT EXISTS trials_family ON trials (family, config)",
            "CREATE INDEX IF NOT EXISTS trials_kind ON trials (kind, family)",
            "CREATE UNIQUE INDEX IF NOT EXISTS trials_ref ON trials (ref) WHERE ref <> ''",
            // append-only: a try, once written, can be neither changed nor removed
            "CREATE TRIGGER IF NOT EXISTS trials_no_update BEFORE UPDATE ON trials BEGIN SELECT RAISE(ABORT, 'the trial registry is append-only'); END",
            "CREATE TRIGGER IF NOT EXISTS trials_no_delete BEFORE DELETE ON trials BEGIN SELECT RAISE(ABORT, 'the trial registry is append-only'); END",
            "CREATE TABLE IF NOT EXISTS meta (k TEXT PRIMARY KEY, v TEXT NOT NULL)",
        ];
        for s in schema {
            if let Err(e) = c.execute_batch(s) {
                log::warn!("trials: {e}");
                return r;
            }
        }
        r.ok = true;
        r
    }
    fn conn(&self) -> Option<Connection> {
        let c = Connection::open(&self.path).ok()?;
        let _ = c.busy_timeout(std::time::Duration::from_millis(5000));
        let _ = c.pragma_update(None, "journal_mode", "WAL");
        Some(c)
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn ok(&self) -> bool {
        self.ok
    }

    /// Appends one try; its id, or 0 when it could not be written. A row with a `ref` already recorded is not added
    /// again (returns that row's id): an ML run is one try however often it is offered.
    pub fn add(&self, t: &Trial) -> i64 {
        if !self.ok || t.family.is_empty() || t.config.is_empty() {
            return 0;
        }
        let _g = lock().lock();
        let Some(c) = self.conn() else { return 0 };
        if !t.r#ref.is_empty() {
            if let Ok(Some(id)) = c.query_row("SELECT id FROM trials WHERE ref = ?", [&t.r#ref], |r| r.get::<_, i64>(0)).optional() {
                return id;
            }
        }
        let detail = crate::data::store::stringify(&Value::Object(t.detail.clone()), 0);
        let daily = (!t.daily.is_empty()).then(|| pack_daily(&t.daily));
        let r = c.execute(
            "INSERT INTO trials (at, kind, origin, who, place, family, config, label, market, timeframe, ref, period_from, \
             period_to, n, sr, skew, kurt, sharpe, net_pct, score_key, score, reference, edge, detail, day0, daily) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26)",
            params![
                t.at,
                t.kind,
                t.origin,
                t.who,
                t.place,
                t.family,
                t.config,
                t.label,
                t.market,
                t.timeframe,
                t.r#ref,
                t.from,
                t.to,
                t.n,
                real(t.sr),
                real(t.skew),
                real(t.kurt),
                real(t.sharpe),
                real(t.net_pct),
                t.score_key,
                real(t.score),
                real(t.reference),
                real(t.edge),
                detail,
                t.day0,
                daily
            ],
        );
        match r {
            Ok(_) => c.last_insert_rowid(),
            Err(e) => {
                log::warn!("trials: {e}");
                0
            }
        }
    }
    pub fn has_ref(&self, r: &str) -> bool {
        if !self.ok || r.is_empty() {
            return false;
        }
        let _g = lock().lock();
        self.conn().and_then(|c| c.query_row("SELECT 1 FROM trials WHERE ref = ?", [r], |_| Ok(())).optional().ok().flatten()).is_some()
    }
    pub fn refs(&self, kind: &str) -> Vec<String> {
        if !self.ok {
            return vec![];
        }
        let _g = lock().lock();
        let Some(c) = self.conn() else { return vec![] };
        let mut st = match c.prepare("SELECT ref FROM trials WHERE kind = ? AND ref <> ''") {
            Ok(s) => s,
            Err(_) => return vec![],
        };
        st.query_map([kind], |r| r.get::<_, String>(0)).map(|it| it.flatten().collect()).unwrap_or_default()
    }
    /// Every row of a family, oldest first, without the daily returns.
    pub fn family(&self, family: &str) -> Vec<Trial> {
        if !self.ok {
            return vec![];
        }
        let _g = lock().lock();
        let Some(c) = self.conn() else { return vec![] };
        let mut st = match c.prepare(&format!("SELECT {COLUMNS} FROM trials WHERE family = ? ORDER BY id")) {
            Ok(s) => s,
            Err(_) => return vec![],
        };
        st.query_map([family], row_of).map(|it| it.flatten().collect()).unwrap_or_default()
    }
    /// Every family of a kind, with how many distinct setups each has.
    pub fn families(&self, kind: &str) -> Vec<Family> {
        if !self.ok {
            return vec![];
        }
        let _g = lock().lock();
        let Some(c) = self.conn() else { return vec![] };
        let mut st = match c.prepare("SELECT family, MAX(market), MAX(timeframe), COUNT(DISTINCT config), MAX(at) FROM trials WHERE kind = ? GROUP BY family ORDER BY family") {
            Ok(s) => s,
            Err(_) => return vec![],
        };
        st.query_map([kind], |r| Ok(Family { family: r.get(0)?, market: r.get(1)?, timeframe: r.get(2)?, configs: r.get(3)?, last: r.get(4)? }))
            .map(|it| it.flatten().collect())
            .unwrap_or_default()
    }
    /// The distinct setups (configs) of each family of a kind.
    pub fn configs_by_family(&self, kind: &str) -> HashMap<String, HashSet<String>> {
        let mut out: HashMap<String, HashSet<String>> = HashMap::new();
        if !self.ok {
            return out;
        }
        let _g = lock().lock();
        let Some(c) = self.conn() else { return out };
        if let Ok(mut st) = c.prepare("SELECT DISTINCT family, config FROM trials WHERE kind = ?") {
            if let Ok(it) = st.query_map([kind], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
                for (f, cfg) in it.flatten() {
                    out.entry(f).or_default().insert(cfg);
                }
            }
        }
        out
    }
    /// One row's daily returns and day0; empty when it has none.
    pub fn daily(&self, id: i64) -> (Vec<f32>, i64) {
        if !self.ok {
            return (vec![], 0);
        }
        let _g = lock().lock();
        let Some(c) = self.conn() else { return (vec![], 0) };
        match c.query_row("SELECT day0, daily FROM trials WHERE id = ?", [id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<Vec<u8>>>(1)?))) {
            Ok((d0, Some(b))) => (unpack_daily(&b), d0),
            _ => (vec![], 0),
        }
    }
    pub fn count(&self) -> i64 {
        if !self.ok {
            return 0;
        }
        let _g = lock().lock();
        self.conn().and_then(|c| c.query_row("SELECT COUNT(*) FROM trials", [], |r| r.get(0)).ok()).unwrap_or(0)
    }
    pub fn meta(&self, k: &str) -> String {
        if !self.ok {
            return String::new();
        }
        let _g = lock().lock();
        self.conn().and_then(|c| c.query_row("SELECT v FROM meta WHERE k = ?", [k], |r| r.get(0)).ok()).unwrap_or_default()
    }
    /// meta is the one table that may change (import markers)
    pub fn set_meta(&self, k: &str, v: &str) {
        if !self.ok {
            return;
        }
        let _g = lock().lock();
        if let Some(c) = self.conn() {
            let _ = c.execute("INSERT OR REPLACE INTO meta (k, v) VALUES (?, ?)", [k, v]);
        }
    }
}

/// The latest row of each setup of a family, in first-tried order.
pub fn latest_per_config(rows: &[Trial]) -> Vec<Trial> {
    let mut out: Vec<Trial> = vec![];
    let mut at: HashMap<String, usize> = HashMap::new();
    for t in rows {
        if let Some(&i) = at.get(&t.config) {
            out[i] = t.clone();
            continue;
        }
        at.insert(t.config.clone(), out.len());
        out.push(t.clone());
    }
    out
}
