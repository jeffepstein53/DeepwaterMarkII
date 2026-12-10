//! Statistics of a list of closed trades sorted by close time (the Qt app's src/account/Stats). Every figure is computed
//! from the trades' net P&L (profit + commission + swap) in the account currency. Dates use the local time zone.
use crate::contracts::display_symbol;
use crate::journal::Trade;
use chrono::{DateTime, Datelike, Local, NaiveDate, Timelike, Utc};
use dw_core::i18n::{is_french, tr, trf};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bucket {
    pub label: String,
    pub pnl: f64,
    pub count: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Day {
    /// "yyyy-MM-dd" (local close day).
    pub date: String,
    pub pnl: f64,
    pub cum: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Axis {
    pub name: String,
    pub score: Option<f64>,
    pub detail: String,
}

/// Non-finite numbers travel as null (`Option`), the profit factor's infinity as `profit_factor_inf`.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub n: usize,
    pub wins: usize,
    pub losses: usize,
    pub breakeven: usize,
    pub net: f64,
    pub gross_profit: f64,
    /// Positive.
    pub gross_loss: f64,
    pub win_rate: Option<f64>,
    pub profit_factor: Option<f64>,
    pub profit_factor_inf: bool,
    pub avg_win: Option<f64>,
    /// Negative.
    pub avg_loss: Option<f64>,
    pub win_loss_ratio: Option<f64>,
    /// Most negative equity drop (<= 0), money.
    pub max_dd: f64,
    /// Largest drop in % of the peak equity (<= 0, fraction); None when the starting balance is unknown.
    pub max_dd_pct: Option<f64>,
    pub current_dd: f64,
    pub recovery_factor: Option<f64>,
    pub consistency: Option<f64>,
    pub profitable_months: usize,
    pub months: usize,
    pub cumulative: Vec<f64>,
    pub drawdown: Vec<f64>,
    pub days: Vec<Day>,
    pub by_month: Vec<Bucket>,
    pub by_quarter: Vec<Bucket>,
    pub by_weekday: Vec<Bucket>,
    pub by_symbol: Vec<Bucket>,
    pub axes: Vec<Axis>,
    pub score: Option<f64>,
}

fn fin(v: f64) -> Option<f64> {
    v.is_finite().then_some(v)
}

/// Session of the open time (UTC hours): Asian 21–07, London 07–12, NY Overlap 12–16, New York 16–21.
pub fn session(open_utc: &Option<DateTime<Utc>>) -> String {
    let h = open_utc.map(|t| t.hour()).unwrap_or(0);
    if (7..12).contains(&h) {
        tr("account", "London")
    } else if (12..16).contains(&h) {
        tr("account", "NY Overlap")
    } else if (16..21).contains(&h) {
        tr("account", "New York")
    } else {
        tr("account", "Asian")
    }
}

/// QLocale short month names (the interface language): "Apr" / "avr.".
pub fn month_short(m: u32) -> &'static str {
    const EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    const FR: [&str; 12] = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
    let i = (m.clamp(1, 12) - 1) as usize;
    if is_french() { FR[i] } else { EN[i] }
}
fn day_name(i: usize) -> String {
    const EN: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    const FR: [&str; 7] = ["Lundi", "Mardi", "Mercredi", "Jeudi", "Vendredi", "Samedi", "Dimanche"];
    if is_french() { FR[i] } else { EN[i] }.to_string()
}

pub fn local_date(t: &Option<DateTime<Utc>>) -> Option<NaiveDate> {
    t.map(|t| t.with_timezone(&Local).date_naive())
}

/// The account's balance when `year` began: the starting balance plus the net P&L of the trades closed before it
/// (`year` 0: the starting balance).
pub fn balance_at_year_start(trades: &[Trade], balance: f64, year: i32) -> f64 {
    if year == 0 {
        return balance;
    }
    balance + trades.iter().filter(|t| local_date(&t.close).is_some_and(|d| d.year() < year)).map(|t| t.net()).sum::<f64>()
}

/// `balance`: the equity before the first trade (the drawdown % is measured against it plus the peak P&L).
pub fn compute(trades: &[Trade], balance: f64) -> Stats {
    let mut s = Stats { n: trades.len(), ..Default::default() };
    let (mut cum, mut peak) = (0.0f64, 0.0f64);
    // drawdown in % needs a starting balance: 0 / unknown gives None ("—"), never 0 % (A5)
    let pct_known = balance.is_finite() && balance > 0.0;
    let mut max_dd_pct = 0.0f64;
    let mut month: BTreeMap<i32, f64> = BTreeMap::new();
    let mut quarter: BTreeMap<i32, f64> = BTreeMap::new();
    let mut month_n: HashMap<i32, usize> = HashMap::new();
    let mut quarter_n: HashMap<i32, usize> = HashMap::new();
    let mut wd = [0.0f64; 7];
    let mut wd_n = [0usize; 7];
    let mut sym: HashMap<String, Bucket> = HashMap::new();
    let mut sym_order: Vec<String> = vec![];
    let mut add_sym = |name: String, v: f64| {
        let b = sym.entry(name.clone()).or_insert_with(|| {
            sym_order.push(name.clone());
            Bucket { label: name, ..Default::default() }
        });
        b.pnl += v;
        b.count += 1;
    };
    for t in trades {
        let v = t.net();
        if v > 0.0 {
            s.wins += 1;
            s.gross_profit += v;
        } else if v < 0.0 {
            s.losses += 1;
            s.gross_loss -= v;
        } else {
            s.breakeven += 1;
        }
        cum += v;
        s.cumulative.push(cum);
        peak = peak.max(cum);
        let dd = cum - peak;
        s.drawdown.push(dd);
        if dd < s.max_dd {
            s.max_dd = dd;
        }
        if pct_known {
            max_dd_pct = max_dd_pct.min((dd / (balance + peak)).max(-1.0));
        }
        // a trade without a usable close date counts in the totals, not in the calendars (A2)
        let d = local_date(&t.close).filter(|d| (1970..=2200).contains(&d.year()));
        let name = display_symbol(&t.symbol);
        let Some(d) = d else {
            add_sym(name, v);
            continue;
        };
        let ds = d.format("%Y-%m-%d").to_string();
        match s.days.last_mut() {
            Some(last) if last.date == ds => {
                last.pnl += v;
                last.cum = cum;
            }
            _ => s.days.push(Day { date: ds, pnl: v, cum }),
        }
        let mk = d.year() * 12 + d.month() as i32 - 1;
        let qk = d.year() * 4 + (d.month() as i32 - 1) / 3;
        *month.entry(mk).or_default() += v;
        *month_n.entry(mk).or_default() += 1;
        *quarter.entry(qk).or_default() += v;
        *quarter_n.entry(qk).or_default() += 1;
        let w = d.weekday().num_days_from_monday() as usize;
        wd[w] += v;
        wd_n[w] += 1;
        add_sym(name, v);
    }
    s.max_dd_pct = if pct_known { Some(max_dd_pct) } else { None };
    s.net = cum;
    s.current_dd = s.drawdown.last().copied().unwrap_or(0.0);
    if s.n > 0 {
        s.win_rate = Some(s.wins as f64 / s.n as f64);
    }
    let mut pf = f64::NAN;
    if s.gross_loss > 0.0 {
        pf = s.gross_profit / s.gross_loss;
    } else if s.gross_profit > 0.0 {
        pf = f64::INFINITY;
        s.profit_factor_inf = true;
    }
    s.profit_factor = fin(pf);
    if s.wins > 0 {
        s.avg_win = Some(s.gross_profit / s.wins as f64);
    }
    if s.losses > 0 {
        s.avg_loss = Some(-s.gross_loss / s.losses as f64);
    }
    if let (Some(w), Some(l)) = (s.avg_win, s.avg_loss) {
        if l < 0.0 {
            s.win_loss_ratio = Some(w / -l);
        }
    }
    if s.max_dd < 0.0 {
        s.recovery_factor = Some(s.net / -s.max_dd);
    }
    if let (Some(&first), Some(&last)) = (month.keys().next(), month.keys().last()) {
        for k in first..=last {
            let b = Bucket {
                label: format!("{} {:02}", month_short((k % 12 + 1) as u32), (k / 12) % 100),
                pnl: month.get(&k).copied().unwrap_or(0.0),
                count: month_n.get(&k).copied().unwrap_or(0),
            };
            if b.count > 0 {
                s.months += 1;
                if b.pnl > 0.0 {
                    s.profitable_months += 1;
                }
            }
            s.by_month.push(b);
        }
        let (qf, ql) = (*quarter.keys().next().unwrap(), *quarter.keys().last().unwrap());
        for k in qf..=ql {
            s.by_quarter.push(Bucket {
                label: trf("account", "Q%1 %2", &[&(k % 4 + 1).to_string(), &(k / 4).to_string()]),
                pnl: quarter.get(&k).copied().unwrap_or(0.0),
                count: quarter_n.get(&k).copied().unwrap_or(0),
            });
        }
        s.consistency = if s.months > 0 { Some(s.profitable_months as f64 / s.months as f64) } else { None };
    }
    for i in 0..7 {
        if wd_n[i] > 0 {
            s.by_weekday.push(Bucket { label: day_name(i), pnl: wd[i], count: wd_n[i] });
        }
    }
    for k in &sym_order {
        s.by_symbol.push(sym[k].clone());
    }
    s.by_symbol.sort_by(|a, b| b.pnl.partial_cmp(&a.pnl).unwrap_or(std::cmp::Ordering::Equal));

    // Performance score (Deepwater's own scale, documented in the panel's tooltip)
    let clamp = |v: f64| fin(v).map(|v| v.clamp(0.0, 100.0));
    let pf3 = if pf.is_infinite() { 3.0 } else { pf };
    let o = |x: Option<f64>| x.unwrap_or(f64::NAN);
    s.axes = vec![
        Axis { name: tr("account", "Win %"), score: clamp(o(s.win_rate) * 100.0), detail: tr("account", "win rate itself") },
        Axis { name: tr("account", "Profit factor"), score: clamp(pf3 / 3.0 * 100.0), detail: tr("account", "profit factor ÷ 3 (3 or more = 100)") },
        Axis { name: tr("account", "Avg win/loss"), score: clamp(o(s.win_loss_ratio) / 2.5 * 100.0),
            detail: tr("account", "average win ÷ average loss ÷ 2.5 (2.5 or more = 100)") },
        Axis { name: tr("account", "Recovery factor"),
            score: clamp(if s.max_dd < 0.0 { o(s.recovery_factor) / 5.0 * 100.0 } else if s.net > 0.0 { 100.0 } else { f64::NAN }),
            detail: tr("account", "net P&L ÷ max drawdown ÷ 5 (5 or more = 100)") },
        Axis { name: tr("account", "Max drawdown"),
            score: clamp(if s.n > 0 { s.max_dd_pct.map(|p| 100.0 * (1.0 + p * 2.0)).unwrap_or(f64::NAN) } else { f64::NAN }),
            detail: tr("account", "100 at no drawdown, 0 at a 50% drawdown") },
        Axis { name: tr("account", "Consistency"), score: clamp(o(s.consistency) * 100.0), detail: tr("account", "share of profitable months") },
    ];
    let known: Vec<f64> = s.axes.iter().filter_map(|a| a.score).collect();
    if known.len() == s.axes.len() {
        s.score = Some(known.iter().sum::<f64>() / known.len() as f64);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Trade;
    use chrono::TimeZone;
    fn t(day: u32, pnl: f64) -> Trade {
        let mut x = Trade::blank();
        x.symbol = "EURUSD".into();
        x.close = Utc.with_ymd_and_hms(2026, 5, day, 12, 0, 0).single();
        x.open = x.close;
        x.pnl = pnl;
        x
    }
    #[test]
    fn basics() {
        crate::test_profile();
        let s = compute(&[t(4, 100.0), t(5, -50.0), t(6, -50.0), t(7, 200.0), t(8, 0.0)], 1000.0);
        assert_eq!((s.wins, s.losses, s.breakeven), (2, 2, 1));
        assert_eq!(s.net, 200.0);
        assert_eq!(s.max_dd, -100.0);
        assert!((s.max_dd_pct.unwrap() - (-100.0 / 1100.0)).abs() < 1e-12);
        assert_eq!(s.profit_factor, Some(3.0));
        assert_eq!(s.win_loss_ratio, Some(150.0 / 50.0));
        assert_eq!(s.recovery_factor, Some(2.0));
        assert_eq!(s.by_month.len(), 1);
        assert_eq!(s.consistency, Some(1.0));
        assert_eq!(s.by_symbol[0].label, "EUR/USD");
        assert!(s.score.is_some());
        let z = compute(&[t(4, 100.0)], 0.0);
        assert!(z.max_dd_pct.is_none());
        assert!(z.profit_factor_inf);
        assert!(z.score.is_none());
    }
    #[test]
    fn a_year_measures_its_drawdown_from_the_balance_it_began_with() {
        crate::test_profile();
        let mut before = t(4, 1000.0);
        before.close = Utc.with_ymd_and_hms(2025, 6, 2, 12, 0, 0).single();
        let all = [before, t(4, 100.0), t(5, -110.0)];
        assert_eq!(balance_at_year_start(&all, 1000.0, 0), 1000.0);
        assert_eq!(balance_at_year_start(&all, 1000.0, 2025), 1000.0);
        assert_eq!(balance_at_year_start(&all, 1000.0, 2026), 2000.0);
        // 2026 alone: a peak of 2000 + 100, then 110 lost
        let s = compute(&all[1..], balance_at_year_start(&all, 1000.0, 2026));
        assert!((s.max_dd_pct.unwrap() - (-110.0 / 2100.0)).abs() < 1e-12);
        let axis = s.axes.iter().find(|a| a.name == tr("account", "Max drawdown")).unwrap();
        assert!((axis.score.unwrap() - 100.0 * (1.0 - 2.0 * 110.0 / 2100.0)).abs() < 1e-9);
        // no base (a part of the trades): no %, no drawdown axis, no score
        let s = compute(&all[1..], f64::NAN);
        assert!(s.max_dd_pct.is_none() && s.score.is_none());
    }
}
