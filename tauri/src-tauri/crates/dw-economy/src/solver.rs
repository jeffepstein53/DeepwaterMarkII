//! The arithmetic behind the odds (the Qt app's macro/MeetingRates and CentralBanksImpl): the meeting-by-meeting path
//! fitted to futures, the outcome distribution, the BoE OIS forward reading, the FOMC dissenters. Pure functions.
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Utc, Weekday};
use regex::Regex;
use serde::Serialize;
use std::sync::OnceLock;

/// Outcome probabilities (0–1) relative to the current rate. NaN when the bank is not priced.
#[derive(Clone, Copy, Debug)]
pub struct Odds {
    pub cut50: f64,
    pub cut25: f64,
    pub hold: f64,
    pub hike25: f64,
    pub hike50: f64,
}
impl Default for Odds {
    fn default() -> Self {
        Odds { cut50: f64::NAN, cut25: f64::NAN, hold: f64::NAN, hike25: f64::NAN, hike50: f64::NAN }
    }
}
impl Odds {
    pub fn valid(&self) -> bool {
        self.hold.is_finite()
    }
    pub fn cut(&self) -> f64 {
        self.cut50 + self.cut25
    }
    pub fn hike(&self) -> f64 {
        self.hike25 + self.hike50
    }
    /// 0 = -50+bps … 4 = +50+bps
    pub fn at(&self, b: usize) -> f64 {
        [self.cut50, self.cut25, self.hold, self.hike25, self.hike50][b.min(4)]
    }
}
impl Serialize for Odds {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let f = |v: f64| if v.is_finite() { Some(v) } else { None };
        let mut st = s.serialize_struct("Odds", 8)?;
        st.serialize_field("cut50", &f(self.cut50))?;
        st.serialize_field("cut25", &f(self.cut25))?;
        st.serialize_field("hold", &f(self.hold))?;
        st.serialize_field("hike25", &f(self.hike25))?;
        st.serialize_field("hike50", &f(self.hike50))?;
        st.serialize_field("cut", &f(self.cut()))?;
        st.serialize_field("hike", &f(self.hike()))?;
        st.serialize_field("valid", &self.valid())?;
        st.end()
    }
}

/// Each contract is the average overnight rate over [start, end).
#[derive(Clone, Copy, Debug)]
pub struct RateContract {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub avg: f64,
}

/// The expected overnight rate after each meeting (effective dates, ascending); NaN where no contract covers it.
/// `hint`: another table's expected move at each meeting (percent): a contract that prices several meetings at once is
/// shared between them as the table shares them, what is left over equally. Without it: equally.
pub fn solve_meeting_rates(r0: f64, eff: &[NaiveDate], cs: &[RateContract], hint: &[f64]) -> Vec<f64> {
    let m = eff.len();
    let hinted = |k: usize| -> f64 { hint.get(k.wrapping_sub(1)).copied().filter(|h| h.is_finite()).unwrap_or(0.0) };
    let mut r = vec![f64::NAN; m + 1];
    r[0] = r0;
    let mut solved = 0usize;
    for c in cs {
        if !c.avg.is_finite() || c.end <= c.start {
            continue;
        }
        let mut w = vec![0.0; m + 1];
        let mut kmax = 0;
        let mut d = c.start;
        while d < c.end {
            let mut k = 0;
            while k < m && eff[k] <= d {
                k += 1;
            }
            w[k] += 1.0;
            kmax = kmax.max(k);
            d += Duration::days(1);
        }
        let t = (c.end - c.start).num_days() as f64;
        if kmax <= solved {
            continue;
        }
        let (mut known, mut wu, mut wuk, mut cum, mut wcum) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for k in 0..=kmax {
            if k <= solved {
                known += w[k] * r[k];
            } else {
                wu += w[k];
                wuk += w[k] * (k - solved) as f64;
                cum += hinted(k);
                wcum += w[k] * cum;
            }
        }
        if wu / t < 0.2 || wuk <= 0.0 {
            continue;
        }
        let delta = (c.avg * t - known - r[solved] * wu - wcum) / wuk;
        for k in solved + 1..=kmax {
            r[k] = r[k - 1] + hinted(k) + delta;
        }
        solved = kmax;
    }
    r[1..].to_vec()
}

/// Outcome odds after each meeting from the expected path (25 bp steps, independent meetings).
pub fn odds_from_path(r0: f64, rates: &[f64]) -> Vec<Odds> {
    const N: usize = 81;
    const Z: usize = 40;
    let mut out = vec![];
    let mut dist = vec![0.0; N];
    dist[Z] = 1.0;
    let mut prev = r0;
    for &r in rates {
        if !r.is_finite() {
            break;
        }
        let steps = (r - prev) / 0.25;
        let k = steps.floor();
        let f = steps - k;
        let k = k as i64;
        let mut nd = vec![0.0; N];
        for i in 0..N {
            if dist[i] == 0.0 {
                continue;
            }
            let a = (i as i64 + k).clamp(0, N as i64 - 1) as usize;
            let b = (i as i64 + k + 1).clamp(0, N as i64 - 1) as usize;
            nd[a] += dist[i] * (1.0 - f);
            nd[b] += dist[i] * f;
        }
        dist = nd;
        prev = r;
        let mut o = Odds { cut50: 0.0, cut25: dist[Z - 1], hold: dist[Z], hike25: dist[Z + 1], hike50: 0.0 };
        for x in &dist[..Z - 1] {
            o.cut50 += x;
        }
        for x in &dist[Z + 2..] {
            o.hike50 += x;
        }
        out.push(o);
    }
    out
}

/// Third Wednesday.
pub fn imm(y: i32, m: u32) -> NaiveDate {
    let mut d = NaiveDate::from_ymd_opt(y, m, 1).unwrap();
    while d.weekday() != Weekday::Wed {
        d += Duration::days(1);
    }
    d + Duration::days(14)
}
pub fn month_code(m: u32) -> char {
    "FGHJKMNQUVXZ".chars().nth((m - 1) as usize).unwrap_or('F')
}

/// Seconds between two moments without Saturdays and Sundays (UTC): nothing is priced then.
pub fn market_seconds(mut a: DateTime<Utc>, b: DateTime<Utc>) -> i64 {
    let mut s = 0;
    while a < b {
        let next = b.min(Utc.from_utc_datetime(&(a.date_naive() + Duration::days(1)).and_hms_opt(0, 0, 0).unwrap()));
        if a.weekday().number_from_monday() <= 5 {
            s += (next - a).num_seconds();
        }
        a = next;
    }
    s
}

/// One day of the Bank of England's instantaneous OIS (SONIA) forward curve (months ahead → forward, %).
#[derive(Clone, Debug)]
pub struct OisCurve {
    pub date: NaiveDate,
    pub months: Vec<f64>,
    pub fwd: Vec<f64>,
}
/// Forward at date t on the curve (flat before the first point, NaN beyond the last).
pub fn ois_forward(c: &OisCurve, t: NaiveDate) -> f64 {
    if c.months.is_empty() || c.months.len() != c.fwd.len() {
        return f64::NAN;
    }
    let m = (t - c.date).num_days() as f64 / 30.4375;
    if m <= c.months[0] {
        return c.fwd[0];
    }
    for k in 1..c.months.len() {
        if m <= c.months[k] {
            let w = (m - c.months[k - 1]) / (c.months[k] - c.months[k - 1]);
            return c.fwd[k - 1] + w * (c.fwd[k] - c.fwd[k - 1]);
        }
    }
    f64::NAN
}
/// Expected Bank-Rate level after each decision: the forward in the middle of the period up to the next decision (at
/// most 45 days after it). r0 = `sonia` when finite, else the forward the day before the first decision.
pub fn boe_meeting_rates(c: &OisCurve, decisions: &[NaiveDate], sonia: f64) -> (Vec<f64>, f64) {
    if decisions.is_empty() {
        return (vec![], f64::NAN);
    }
    let r0 = if sonia.is_finite() { sonia } else { ois_forward(c, decisions[0] - Duration::days(1)) };
    let r = decisions
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let gap = if i + 1 < decisions.len() { (decisions[i + 1] - *e).num_days() } else { 60 };
            ois_forward(c, *e + Duration::days((gap / 2).min(45)))
        })
        .collect();
    (r, r0)
}

/// FOMC statement, the text after "Voting against the action were": one entry per dissenter with the move each group
/// preferred. bp: +n hike, -n cut, 0 no change, None when the statement gives no preference.
pub fn fomc_dissenters(voting_against: &str) -> Vec<(String, Option<i32>)> {
    fn names(who: &str) -> Vec<String> {
        let mut who = who.trim().to_string();
        while who.ends_with('.') || who.ends_with(',') {
            who.pop();
        }
        if let Some(w) = who.strip_prefix("and ") {
            who = w.to_string();
        }
        static SEP: OnceLock<Regex> = OnceLock::new();
        SEP.get_or_init(|| Regex::new(r",\s*(?:and\s+)?|\s+and\s+").unwrap()).split(&who).map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect()
    }
    fn preference(clause: &str) -> Option<i32> {
        static SIZE: OnceLock<Regex> = OnceLock::new();
        let size = SIZE.get_or_init(|| Regex::new(r"by ([\d]+(?:[-\s]\d+)?/\d+|[\d.]+) percentage point").unwrap());
        let mut bp = 25;
        if let Some(m) = size.captures(clause) {
            let f = &m[1];
            let mut v: f64 = f.parse().unwrap_or(0.0);
            if f.contains('/') {
                let sp = f.rfind(['-', ' ']);
                let fr = match sp { Some(p) => &f[p + 1..], None => f };
                let whole: f64 = sp.map(|p| f[..p].parse().unwrap_or(0.0)).unwrap_or(0.0);
                let (a, b) = fr.split_once('/').unwrap_or((fr, "1"));
                v = whole + a.parse::<f64>().unwrap_or(0.0) / b.parse::<f64>().unwrap_or(1.0).max(1.0);
            }
            if v > 0.0 {
                bp = (v * 100.0).round() as i32;
            }
        }
        static NO: OnceLock<Regex> = OnceLock::new();
        static UP: OnceLock<Regex> = OnceLock::new();
        static DOWN: OnceLock<Regex> = OnceLock::new();
        if NO.get_or_init(|| Regex::new(r"\bno change\b|\bto (?:maintain|leave)\b").unwrap()).is_match(clause) {
            return Some(0);
        }
        if UP.get_or_init(|| Regex::new(r"\bto (?:raise|increase)\b").unwrap()).is_match(clause) {
            return Some(bp);
        }
        if DOWN.get_or_init(|| Regex::new(r"\bto (?:lower|reduce|cut)\b").unwrap()).is_match(clause) {
            return Some(-bp);
        }
        None
    }
    static GRP: OnceLock<fancy_regex::Regex> = OnceLock::new();
    let grp = GRP.get_or_init(|| {
        fancy_regex::Regex::new(r"^(.+?),?\s+who\s+(?:would have )?preferred\b(.*?)(?:,\s+and\s+(?=[A-Z])|;\s*(?:and\s+)?|\.(?=\s|$)|$)").unwrap()
    });
    let mut out = vec![];
    let mut rest = voting_against.trim().to_string();
    while !rest.is_empty() {
        let Ok(Some(m)) = grp.captures(&rest) else { break };
        let all = m.get(0).unwrap();
        if all.as_str().is_empty() {
            break;
        }
        let bp = preference(m.get(2).map(|x| x.as_str()).unwrap_or(""));
        for n in names(m.get(1).map(|x| x.as_str()).unwrap_or("")) {
            out.push((n, bp));
        }
        rest = rest[all.end()..].trim().to_string();
    }
    for n in names(&rest) {
        out.push((n, None));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    // tests/calendar of the Qt app: the meeting path and the odds
    #[test]
    fn path_and_odds() {
        // one meeting on the 16th of a 30-day month, contract average 3.75 + half a cut → 25 bp cut after it
        let eff = [d(2026, 12, 11)];
        let c = RateContract { start: d(2026, 12, 1), end: d(2027, 1, 1), avg: 3.875 - 0.25 * 21.0 / 31.0 };
        let r = solve_meeting_rates(3.875, &eff, &[c], &[]);
        assert!((r[0] - 3.625).abs() < 1e-9, "{r:?}");
        let o = odds_from_path(3.875, &[3.8125]);
        assert!((o[0].hold - 0.75).abs() < 1e-9 && (o[0].cut25 - 0.25).abs() < 1e-9);
        let o2 = odds_from_path(3.875, &[3.8125, 3.5]);
        assert!((o2[1].cut() - 1.0).abs() < 1e-9 && (o2[1].cut50 - 0.4375).abs() < 1e-9);
        assert_eq!(imm(2026, 12), d(2026, 12, 16));
    }
    #[test]
    fn dissenters() {
        let v = fomc_dissenters("Stephen I. Miran, who preferred to lower the target range for the federal funds rate by 1/2 percentage point at this meeting, and Austan D. Goolsbee and Jeffrey R. Schmid, who preferred no change to the target range for the federal funds rate at this meeting.");
        assert_eq!(v, vec![("Stephen I. Miran".to_string(), Some(-50)), ("Austan D. Goolsbee".to_string(), Some(0)), ("Jeffrey R. Schmid".to_string(), Some(0))]);
    }
    #[test]
    fn weekends() {
        let fri = Utc.with_ymd_and_hms(2026, 11, 27, 12, 0, 0).unwrap();
        let mon = Utc.with_ymd_and_hms(2026, 11, 30, 12, 0, 0).unwrap();
        assert_eq!(market_seconds(fri, mon), 24 * 3600);
    }
}
