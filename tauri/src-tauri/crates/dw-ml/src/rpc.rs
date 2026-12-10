//! RPC methods `ml.*` (typed wrappers: ui/api/ml.ts) and what the page's charts read from a run's files.
use crate::catalog;
use crate::comparison;
use crate::datasets::{self as ds, Dataset, DatasetSpec, SourceKind};
use crate::environment as env;
use crate::runs::{self, Run, RunState};
use crate::tools;
use anyhow::{anyhow, Result};
use dw_core::i18n::tr;
use dw_core::Registry;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Empty {}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Id {
    id: String,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct InstallArgs {
    torch: bool,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct FamilyArgs {
    family: Option<i32>,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct BuildArgs {
    /// prices | macro | cot | csv | technical-data
    source: String,
    key: String,
    interval: String,
    rows: i64,
    keep_warm: bool,
    order_flow: bool,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ReadArgs {
    id: String,
    columns: Vec<String>,
    last_rows: Option<usize>,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RowsArgs {
    id: String,
    last_rows: Option<usize>,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ChartArgs {
    id: String,
    /// at most this many points (0: 20 000)
    most: usize,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct StartArgs {
    job: Value,
    dataset_id: String,
    name: String,
    by: String,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct CompareArgs {
    run_ids: Vec<String>,
    /// ml_compare's own arguments (run_ids or the filters), as an agent gave them
    args: Option<Value>,
    /// the environment those arguments came from (-1 = none)
    env: Option<i32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    running: bool,
    run_id: String,
    name: String,
    stage: String,
    pct: f64,
    by: String,
    env_ready: bool,
    datasets: usize,
    runs: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Family {
    index: i32,
    id: String,
    algos: Vec<catalog::Algo>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Key {
    key: String,
    label: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Sources {
    prices: Vec<Key>,
    #[serde(rename = "macro")]
    macro_: Vec<Key>,
    cot: Vec<Key>,
    technical: Vec<Key>,
    timeframes: Vec<String>,
    level_columns: Vec<String>,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Assign {
    pub dates: Vec<String>,
    pub label: Vec<i64>,
    pub score: Vec<f64>,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PredLines {
    pub dates: Vec<String>,
    pub a: Vec<f64>,
    pub p: Vec<f64>,
    pub s1: Vec<f64>,
    pub s2: Vec<f64>,
    pub lo: f64,
    pub hi: f64,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Equity {
    pub d: Vec<String>,
    pub pos: Vec<f64>,
    pub a: Vec<f64>,
    pub b: Vec<f64>,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Chart {
    pub assign: Option<Assign>,
    pub pred: Option<PredLines>,
    pub equity: Option<Equity>,
    /// the columns of `predictions.csv` / `assignments.csv` / `equity.csv` each read row came from
    pub rows: usize,
}

/// Every k-th index of n so that at most `most` remain, the last one always kept (the latest row is ringed on maps).
fn thin_index(n: usize, most: usize) -> Vec<usize> {
    let mut idx = vec![];
    if n == 0 {
        return idx;
    }
    let step = if n > most { n as f64 / most as f64 } else { 1.0 };
    let mut i = 0.0;
    while (i as usize) < n {
        idx.push(i as usize);
        i += step;
    }
    if *idx.last().unwrap() != n - 1 {
        idx.push(n - 1);
    }
    idx
}
fn pick<T: Clone>(v: &[T], idx: &[usize]) -> Vec<T> {
    idx.iter().filter_map(|&i| v.get(i).cloned()).collect()
}
fn to_d(s: &str) -> f64 {
    s.trim().parse::<f64>().unwrap_or(0.0)
}
fn csv_rows(path: &str) -> Vec<Vec<String>> {
    if path.is_empty() {
        return vec![];
    }
    let Ok(text) = std::fs::read_to_string(path) else { return vec![] };
    text.lines().skip(1).map(|l| l.trim_end_matches('\r').split(',').map(|s| s.to_string()).collect()).collect()
}
pub fn read_assign(path: &str, most: usize) -> Assign {
    let mut a = Assign::default();
    for c in csv_rows(path) {
        if c.len() < 5 {
            continue;
        }
        a.dates.push(c[0].chars().take(10).collect());
        a.label.push(c[1].trim().parse::<i64>().unwrap_or(0));
        a.score.push(to_d(&c[2]));
        a.x.push(to_d(&c[3]));
        a.y.push(to_d(&c[4]));
    }
    if a.label.len() > most {
        let idx = thin_index(a.label.len(), most);
        a = Assign { dates: pick(&a.dates, &idx), label: pick(&a.label, &idx), score: pick(&a.score, &idx), x: pick(&a.x, &idx), y: pick(&a.y, &idx) };
    }
    a
}
/// Test period: regression → actual vs predicted; classification → rolling hit rate (30 rows), computed on every row
/// before thinning.
pub fn pred_lines(path: &str, classification: bool, most: usize) -> PredLines {
    let mut l = PredLines::default();
    for c in csv_rows(path) {
        if c.len() < 3 {
            continue;
        }
        l.dates.push(c[0].chars().take(10).collect());
        l.a.push(to_d(&c[1]));
        l.p.push(to_d(&c[2]));
    }
    let n = l.a.len();
    let r = |v: f64| v.round() as i64;
    if classification {
        let w = 30.min(n);
        let mut hit = 0i64;
        for i in 0..n {
            if r(l.a[i]) == r(l.p[i]) {
                hit += 1;
            }
            if i >= w && r(l.a[i - w]) == r(l.p[i - w]) {
                hit -= 1;
            }
            l.s1.push(hit as f64 / (i + 1).min(w) as f64);
        }
    } else {
        l.s1 = l.a.clone();
        l.s2 = l.p.clone();
    }
    l.lo = f64::INFINITY;
    l.hi = f64::NEG_INFINITY;
    for v in l.s1.iter().chain(l.s2.iter()) {
        l.lo = l.lo.min(*v);
        l.hi = l.hi.max(*v);
    }
    if classification {
        l.lo = 0.0;
        l.hi = 1.0;
    }
    if !(l.hi - l.lo >= 1e-12) {
        if !l.lo.is_finite() || !l.hi.is_finite() {
            l.lo = 0.0;
            l.hi = 0.0;
        }
        l.hi += 1.0;
        l.lo -= 1.0;
    }
    if most > 0 && n > most {
        let idx = thin_index(n, most);
        l.dates = pick(&l.dates, &idx);
        l.a = pick(&l.a, &idx);
        l.p = pick(&l.p, &idx);
        l.s1 = pick(&l.s1, &idx);
        if !l.s2.is_empty() {
            l.s2 = pick(&l.s2, &idx);
        }
    }
    l
}
pub fn read_equity(path: &str, most: usize) -> Equity {
    let mut e = Equity::default();
    for c in csv_rows(path) {
        if c.len() < 5 {
            continue;
        }
        e.d.push(c[0].chars().take(10).collect());
        e.pos.push(to_d(&c[2]));
        e.a.push(to_d(&c[3]));
        e.b.push(to_d(&c[4]));
    }
    if most > 0 && e.a.len() > most {
        let idx = thin_index(e.a.len(), most);
        e = Equity { d: pick(&e.d, &idx), pos: pick(&e.pos, &idx), a: pick(&e.a, &idx), b: pick(&e.b, &idx) };
    }
    e
}
pub fn chart_of(r: &Run, most: usize) -> Chart {
    let mut c = Chart::default();
    if r.state != RunState::Done {
        return c;
    }
    let most = if most == 0 { 20_000 } else { most };
    let fam = r.family();
    if fam == "unsupervised" || fam == "self_supervised" {
        let a = read_assign(&runs::run_file(r, "assignments.csv"), most);
        c.rows = a.label.len();
        c.assign = Some(a);
    } else if fam == "reinforcement" {
        let e = read_equity(&runs::run_file(r, "equity.csv"), most);
        c.rows = e.a.len();
        c.equity = Some(e);
    } else {
        let p = pred_lines(&runs::run_file(r, "predictions.csv"), r.result["task"].as_str() == Some("classification"), most);
        c.rows = p.a.len();
        c.pred = Some(p);
    }
    c
}

fn status() -> Status {
    let list = runs::list();
    let cur = list.iter().find(|r| r.state == RunState::Running);
    Status {
        running: runs::running(),
        run_id: cur.map(|r| r.id.clone()).unwrap_or_default(),
        name: cur.map(|r| r.name.clone()).unwrap_or_default(),
        stage: cur.map(|r| r.stage.clone()).unwrap_or_default(),
        pct: cur.map(|r| r.pct).unwrap_or(0.0),
        by: cur.map(|r| r.by.clone()).unwrap_or_default(),
        env_ready: env::status().ready(),
        datasets: ds::dataset_count(),
        runs: list.len(),
    }
}

fn sources() -> Sources {
    use dw_market::instruments as mi;
    let prices = mi::instruments()
        .iter()
        .map(|i| {
            let d = mi::display(&i.symbol);
            Key { key: i.symbol.to_string(), label: if i.name == d { d } else { format!("{d}  —  {}", i.name) } }
        })
        .collect();
    let macro_ = dw_economy::registry::economies().iter().map(|e| Key { key: e.iso2.into(), label: tr("economy", e.name) }).collect();
    let cot = dw_positioning::cot::MARKETS.iter().map(|m| Key { key: m.id.into(), label: format!("{}  —  {}", m.short_name, m.contract) }).collect();
    let technical = dw_data::technicaldata::store()
        .pairs()
        .into_iter()
        .map(|m| {
            let label = format!("{}{}", dw_data::technicaldata::types::binance_symbol(&m), if m.starts_with("DUKASCOPY:") { "  —  Dukascopy" } else { "  —  Binance" });
            Key { key: m, label }
        })
        .collect();
    Sources {
        prices,
        macro_,
        cot,
        technical,
        timeframes: dw_data::technicaldata::types::timeframes().iter().map(|t| t.name.to_string()).collect(),
        level_columns: ds::level_columns().iter().map(|s| s.to_string()).collect(),
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| anyhow!("{e}"))
}

pub fn register(r: &mut Registry) {
    // the ML page's test hooks (DW_ML_PICK): their "ml-pick: …" lines on stderr, as the Qt app's qInfo
    r.method("ml.hookLog", |a: serde_json::Value| async move {
        if std::env::var_os("DW_ML_PICK").is_some() {
            eprintln!("{}", a["line"].as_str().unwrap_or_default().chars().take(4000).collect::<String>());
        }
        Ok(())
    });
    r.method("ml.environment", |_: Empty| async { Ok(env::view()) });
    r.method("ml.refreshEnvironment", |_: Empty| async {
        env::refresh();
        Ok(env::view())
    });
    r.method("ml.install", |a: InstallArgs| async move {
        env::install(a.torch).map_err(|e| anyhow!(e))?;
        Ok(env::view())
    });
    r.method("ml.cancelInstall", |_: Empty| async {
        env::cancel_install();
        Ok(true)
    });
    r.method("ml.status", |_: Empty| async { blocking(status).await });
    r.method("ml.algos", |_: Empty| async { Ok(catalog::algos()) });
    r.method("ml.methods", |a: FamilyArgs| async move {
        let fams: Vec<Family> = (0..5).filter(|f| a.family.map(|x| x == *f).unwrap_or(true)).map(|f| Family { index: f, id: catalog::family_id(f), algos: catalog::algos_for(f) }).collect();
        Ok(fams)
    });
    r.method("ml.sources", |_: Empty| async { blocking(sources).await });
    r.method("ml.datasets", |_: Empty| async { blocking(ds::list_datasets).await });
    r.method("ml.dataset", |a: Id| async move { blocking(move || ds::with_levels(ds::dataset_by_id(&a.id))).await });
    r.method("ml.readDataset", |a: ReadArgs| async move {
        blocking(move || -> Result<Value> {
            let d = ds::dataset_by_id(&a.id);
            if !d.ok() {
                return Err(anyhow!(d.error));
            }
            let head = {
                use std::io::BufRead;
                let f = std::fs::File::open(&d.path)?;
                std::io::BufReader::new(f).lines().next().transpose()?.unwrap_or_default()
            };
            let header = ds::csv_cells(head.trim_end_matches('\r'));
            let mut idx = vec![];
            if !d.date_column.is_empty() {
                if let Some(k) = header.iter().position(|h| *h == d.date_column) {
                    idx.push(k);
                }
            }
            for c in if a.columns.is_empty() { &d.numeric } else { &a.columns } {
                if let Some(k) = header.iter().position(|h| h == c) {
                    if !idx.contains(&k) {
                        idx.push(k);
                    }
                }
            }
            let rows: Vec<Vec<String>> = ds::last_lines(&d.path, a.last_rows.unwrap_or(20).clamp(1, 200))
                .iter()
                .map(|l| {
                    let c = ds::csv_cells(l);
                    idx.iter().map(|k| c.get(*k).cloned().unwrap_or_default()).collect()
                })
                .collect();
            Ok(json!({ "id": d.id, "rows": d.rows, "header": idx.iter().map(|k| header[*k].clone()).collect::<Vec<_>>(), "last": rows }))
        })
        .await?
    });
    r.method("ml.build", |a: BuildArgs| async move {
        let kind = match a.source.as_str() {
            "prices" => SourceKind::Prices,
            "macro" => SourceKind::Macro,
            "cot" => SourceKind::Cot,
            "csv" => SourceKind::Csv,
            "technical-data" | "technical_data" | "markets" | "charts-data" => SourceKind::TechnicalData,
            _ => return Err(anyhow!("unknown source {}", a.source)),
        };
        let spec = DatasetSpec { kind, key: a.key, interval: a.interval, rows: a.rows, keep_warm: a.keep_warm, order_flow: a.order_flow, as_of: 0 };
        let d: Dataset = ds::build(spec).await;
        blocking(move || ds::with_levels(d)).await
    });
    // the first call reads every run's files (a few hundred JSON): not on an async worker
    r.method("ml.runs", |_: Empty| async { blocking(runs::list).await });
    r.method("ml.run", |a: Id| async move { blocking(move || runs::with_points(&a.id)).await });
    r.method("ml.runReport", |a: Id| async move { blocking(move || runs::find(&a.id).map(|r| tools::run_report(&r))).await });
    r.method("ml.runRows", |a: RowsArgs| async move {
        blocking(move || -> Result<Value> {
            let r = runs::find(&a.id).ok_or_else(|| anyhow!("no such run"))?;
            if r.state != RunState::Done {
                return Err(anyhow!("the run is not finished"));
            }
            let (file, header, rows) = tools::rows_of(&r, a.last_rows.unwrap_or(20).clamp(1, 5000)).ok_or_else(|| anyhow!("no rows for this run"))?;
            Ok(json!({ "file": file, "header": header, "rows": rows }))
        })
        .await?
    });
    r.method("ml.chart", |a: ChartArgs| async move { blocking(move || runs::find(&a.id).map(|r| chart_of(&r, a.most))).await });
    r.method("ml.start", |a: StartArgs| async move {
        let d = blocking({
            let id = a.dataset_id.clone();
            move || ds::dataset_by_id(&id)
        })
        .await?;
        if !d.ok() {
            return Err(anyhow!(if d.error.is_empty() { tr("ai", "Load a data set first.") } else { d.error }));
        }
        let id = runs::start(&a.job, &d.path, &d.title, &a.name, &a.by).map_err(|e| anyhow!(e))?;
        Ok(json!({ "id": id }))
    });
    r.method("ml.stop", |a: Id| async move {
        let cur = runs::current();
        if a.id.is_empty() || a.id == cur {
            runs::stop();
            return Ok(true);
        }
        Ok(false)
    });
    r.method("ml.remove", |a: Id| async move { blocking(move || runs::remove(&a.id)).await });
    r.method("ml.similar", |a: Id| async move { blocking(move || comparison::similar_to(&a.id)).await });
    r.method("ml.compare", |a: CompareArgs| async move {
        blocking(move || {
            let chosen: Vec<Run> = match a.args {
                Some(args) => comparison::choose(&args, a.env.unwrap_or(-1), 0).0,
                None => {
                    let all = runs::list();
                    a.run_ids.iter().filter_map(|id| all.iter().find(|r| &r.id == id).cloned()).collect()
                }
            };
            let inp = comparison::gather(&chosen);
            if inp.items.len() < 2 {
                return json!({ "finished": inp.items.len(), "report": null });
            }
            json!({ "finished": inp.items.len(), "report": comparison::build(&inp) })
        })
        .await
    });
}
