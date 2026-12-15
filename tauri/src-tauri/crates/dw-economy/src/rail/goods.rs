//! Rail freight by type of goods: the sources' own categories (the STB's 22 commodity groups, Statistics Canada's 64
//! carloading components plus intermodal, Eurostat's 20 NST 2007 groups) gathered into ten families shared by every
//! country, so a family keeps its name and place whichever country is shown; each family lists the categories it
//! holds. Then the latest period against the same period a year earlier, and a short history per family.
use super::parse::{Bag, Pts};
use chrono::{Duration, NaiveDate};
use serde::Serialize;
use std::collections::BTreeMap;

/// The families, in their default order (English; the interface translates).
pub const FAMILIES: &[(&str, &str)] = &[
    ("coal", "Coal & coke"),
    ("energy", "Petroleum & gas"),
    ("chem", "Chemicals & fertilisers"),
    ("agri", "Grain, farm & food"),
    ("minerals", "Minerals & aggregates"),
    ("metals", "Metals & ores"),
    ("forest", "Forest products"),
    ("vehicles", "Vehicles & machinery"),
    ("intermodal", "Intermodal & containers"),
    ("other", "Waste & other"),
];

/// The STB's 22 commodity categories (EP 724, as the sheet names them) → family.
pub const US_FAMILY: &[(&str, &str)] = &[
    ("Coal", "coal"),
    ("Coke", "coal"),
    ("Petroleum Products", "energy"),
    ("Chemicals", "chem"),
    ("Grain", "agri"),
    ("Farm Products except Grain", "agri"),
    ("Grain Mill Products", "agri"),
    ("Food and Kindred Products", "agri"),
    ("Crushed Stone, Sand and Gravel", "minerals"),
    ("Non Metallic Minerals", "minerals"),
    ("Stone, Clay and Glass Products", "minerals"),
    ("Metallic Ores", "metals"),
    ("Metals", "metals"),
    ("Iron and Steel Scrap", "metals"),
    ("Lumber and Wood Products", "forest"),
    ("Primary Forest Products", "forest"),
    ("Pulp, Paper and Allied Products", "forest"),
    ("Motor Vehicles and Equipment", "vehicles"),
    ("Containers", "intermodal"),
    ("Trailers", "intermodal"),
    ("Waste and Scrap Materials", "other"),
    ("All Other", "other"),
];

/// Statistics Canada table 23-10-0216-01, "Railway carloading components": member id, name, family. 2 = total
/// non-intermodal traffic loaded (the sum of 3–66), 73 = total intermodal traffic loaded.
pub const CA_COMPONENTS: &[(u32, &str, &str)] = &[
    (3, "Wheat", "agri"),
    (4, "Other cereal grains", "agri"),
    (5, "Fresh, chilled or dried vegetables", "agri"),
    (6, "Fresh, chilled or dried fruit and nuts", "agri"),
    (7, "Canola", "agri"),
    (8, "Other oil seeds and nuts, other agricultural product", "agri"),
    (9, "Animal feed and products", "agri"),
    (10, "Meat, fish, seafood and preparations", "agri"),
    (11, "Milled grain production and preparations, bakery products", "agri"),
    (12, "Animal or vegetable fats, oils and flours", "agri"),
    (13, "Sugar", "agri"),
    (14, "Prepared food stuffs, not elsewhere classified", "agri"),
    (15, "Alcoholic and non-alcoholic beverages", "agri"),
    (16, "Sand, gravel and crushed stone", "minerals"),
    (17, "Salt", "minerals"),
    (18, "Phosphate rock", "minerals"),
    (19, "Sulphur", "chem"),
    (20, "Gypsum", "minerals"),
    (21, "Other non-metallic minerals", "minerals"),
    (22, "Iron ores and concentrates", "metals"),
    (23, "Copper ores and concentrates", "metals"),
    (24, "Nickel ores and concentrates", "metals"),
    (25, "Lead ores and concentrates", "metals"),
    (26, "Zinc ores and concentrates", "metals"),
    (27, "Other metallic ores and concentrates", "metals"),
    (28, "Coal", "coal"),
    (29, "Gasoline and aviation turbine fuel", "energy"),
    (30, "Fuel oils and crude petroleum", "energy"),
    (31, "Gaseous hydrocarbons, including liquid petroleum gas (LPG's)", "energy"),
    (32, "Coal coke and petroleum coke", "coal"),
    (33, "Other refined petroleum and coal products", "energy"),
    (34, "Sulphuric acid", "chem"),
    (35, "Alumina", "metals"),
    (36, "Other basic chemicals", "chem"),
    (37, "Potash", "chem"),
    (38, "Fertilizers (excluding potash)", "chem"),
    (39, "Other chemical products and preparations", "chem"),
    (40, "Plastic and rubber", "chem"),
    (41, "Logs and other wood in the rough", "forest"),
    (42, "Wood chips", "forest"),
    (43, "Lumber", "forest"),
    (44, "Other wood products (plywood, veneer)", "forest"),
    (45, "Wood pulp", "forest"),
    (46, "Newsprint", "forest"),
    (47, "Paper and paperboard, except printed products", "forest"),
    (48, "Cement", "minerals"),
    (49, "Other non-metallic mineral products", "minerals"),
    (50, "Iron and steel, primary or semi-finished", "metals"),
    (51, "Copper, primary or semi-finished", "metals"),
    (52, "Aluminum, primary or semi-finished", "metals"),
    (53, "Other non-ferrous metal, primary or semi-finished", "metals"),
    (54, "Articles of base metal", "metals"),
    (55, "Machinery", "vehicles"),
    (56, "Automobiles and mini-vans", "vehicles"),
    (57, "Freight motor vehicles", "vehicles"),
    (58, "Other vehicles", "vehicles"),
    (59, "Parts and accessories for motor vehicles", "vehicles"),
    (60, "Other transportation equipment", "vehicles"),
    (61, "Metallic waste and scrap", "metals"),
    (62, "Non-metallic waste and scrap", "other"),
    (63, "Other manufactured and miscellaneous goods", "other"),
    (64, "Pool car traffic of freight forwarder and ship associated", "other"),
    (65, "Mixed loads or unidentified freight", "other"),
    (66, "Less than carload shipments", "other"),
    (73, "Total intermodal traffic loaded", "intermodal"),
];
pub const CA_NON_INTERMODAL: u32 = 2;
pub const CA_INTERMODAL: u32 = 73;

/// Eurostat's NST 2007 groups: code, short name, family. Groups 18 and 19 ("grouped" and "unidentifiable" goods) are
/// mostly containers on rail: they go with intermodal.
pub const NST: &[(&str, &str, &str)] = &[
    ("GT01", "Agriculture, forestry and fishing products", "agri"),
    ("GT02", "Coal, lignite, crude petroleum and natural gas", "coal"),
    ("GT03", "Metal ores, other mining and quarrying products", "minerals"),
    ("GT04", "Food products, beverages and tobacco", "agri"),
    ("GT05", "Textiles and leather", "other"),
    ("GT06", "Wood, pulp, paper and printed matter", "forest"),
    ("GT07", "Coke and refined petroleum products", "energy"),
    ("GT08", "Chemicals, rubber, plastics, nuclear fuel", "chem"),
    ("GT09", "Other non-metallic mineral products", "minerals"),
    ("GT10", "Basic and fabricated metals", "metals"),
    ("GT11", "Machinery and equipment", "vehicles"),
    ("GT12", "Transport equipment", "vehicles"),
    ("GT13", "Furniture and other manufactured goods", "other"),
    ("GT14", "Secondary raw materials and waste", "other"),
    ("GT15", "Mail and parcels", "other"),
    ("GT16", "Equipment for transporting goods (empty containers, pallets)", "intermodal"),
    ("GT17", "Removals and other non-market goods", "other"),
    ("GT18", "Grouped goods (mixed, mostly in containers)", "intermodal"),
    ("GT19", "Unidentifiable goods (mostly in containers)", "intermodal"),
    ("GT20", "Other goods n.e.c.", "other"),
];

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Family {
    pub id: String,
    /// The source's categories in it (English).
    pub members: Vec<String>,
    /// The latest window's total and the same window a year earlier (None: no year earlier to compare).
    pub value: f64,
    pub prev: Option<f64>,
    /// Its share of the window's total, 0–1, and its change on a year earlier (0.05 = +5%).
    pub share: f64,
    pub change: Option<f64>,
    /// A short history: (period's first day, the period's total), oldest first.
    pub spark: Pts,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Goods {
    pub source: String,
    /// "carloads" (STB: carloads, and containers / trailers for intermodal) or "t" (tonnes)
    pub unit: String,
    /// W (weeks), M (months), A (years): the periods summed in the window
    pub freq: String,
    /// How many periods the window holds (13 weeks, 3 months, 1 year), the first and last, and the year earlier's.
    pub periods: usize,
    pub from: String,
    pub to: String,
    pub prev_from: Option<String>,
    pub prev_to: Option<String>,
    pub total: f64,
    pub prev_total: Option<f64>,
    /// Largest first.
    pub families: Vec<Family>,
    /// What the sparklines sum: "4w" (4 weeks), "m" (a month), "a" (a year).
    pub spark_step: String,
}

fn parse_day(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()
}
fn day(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// Series of a source's categories → per family: date → sum. `fam` gives a category's family (None: not counted).
fn by_family<'a>(bag: &'a Bag, fam: impl Fn(&str) -> Option<&'static str>) -> (BTreeMap<&'static str, BTreeMap<&'a str, f64>>, BTreeMap<&'static str, Vec<String>>) {
    let mut sums: BTreeMap<&'static str, BTreeMap<&str, f64>> = BTreeMap::new();
    let mut members: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    for (cat, pts) in bag {
        let Some(f) = fam(cat) else { continue };
        members.entry(f).or_default().push(cat.clone());
        let m = sums.entry(f).or_default();
        for (d, v) in pts {
            *m.entry(d.as_str()).or_default() += v;
        }
    }
    (sums, members)
}

/// The families' rows from their sums over the window's periods (`now`) and the year earlier's (`prev`, same length,
/// None when there is no year earlier), largest first; families with nothing in either window left out.
fn rows(sums: &BTreeMap<&'static str, BTreeMap<&str, f64>>, members: &BTreeMap<&'static str, Vec<String>>, now: &[String], prev: Option<&[String]>,
    spark: impl Fn(&BTreeMap<&str, f64>) -> Pts) -> (Vec<Family>, f64, Option<f64>) {
    let total_of = |m: &BTreeMap<&str, f64>, ds: &[String]| ds.iter().map(|d| m.get(d.as_str()).copied().unwrap_or(0.0)).sum::<f64>();
    let mut out = vec![];
    for (f, m) in sums {
        let value = total_of(m, now);
        let p = prev.map(|ds| total_of(m, ds));
        if value <= 0.0 && p.unwrap_or(0.0) <= 0.0 {
            continue;
        }
        out.push(Family {
            id: f.to_string(),
            members: members.get(f).cloned().unwrap_or_default(),
            value,
            prev: p,
            share: 0.0,
            change: p.filter(|p| *p > 0.0).map(|p| value / p - 1.0),
            spark: spark(m),
        });
    }
    let total: f64 = out.iter().map(|f| f.value).sum();
    let prev_total = prev.map(|_| out.iter().filter_map(|f| f.prev).sum::<f64>());
    for f in &mut out {
        f.share = if total > 0.0 { f.value / total } else { 0.0 };
    }
    out.sort_by(|a, b| b.value.partial_cmp(&a.value).unwrap_or(std::cmp::Ordering::Equal).then(a.id.cmp(&b.id)));
    (out, total, prev_total)
}

/// US (STB EP 724, weekly): the last 13 weeks against the same 13 weeks a year earlier (52 weeks back: the same
/// weekdays); weeks with no week a year earlier are left out of both sides, so both hold the same weeks. Sparklines:
/// 4-week totals over the last two years.
pub fn us(bag: &Bag) -> Option<Goods> {
    let fam = |c: &str| US_FAMILY.iter().find(|x| x.0.eq_ignore_ascii_case(c)).map(|x| x.1);
    let (sums, members) = by_family(bag, fam);
    let mut weeks: Vec<&str> = sums.values().flat_map(|m| m.keys().copied()).collect();
    weeks.sort();
    weeks.dedup();
    let last13: Vec<&str> = weeks.iter().rev().take(13).rev().copied().collect();
    if last13.is_empty() {
        return None;
    }
    let have: std::collections::BTreeSet<&str> = weeks.iter().copied().collect();
    let back = |d: &str| parse_day(d).map(|x| day(x - Duration::days(364)));
    let paired: Vec<(String, String)> = last13.iter().filter_map(|d| back(d).filter(|p| have.contains(p.as_str())).map(|p| (d.to_string(), p))).collect();
    let (now, prev): (Vec<String>, Option<Vec<String>>) = if paired.is_empty() {
        (last13.iter().map(|s| s.to_string()).collect(), None)
    } else {
        (paired.iter().map(|x| x.0.clone()).collect(), Some(paired.iter().map(|x| x.1.clone()).collect()))
    };
    // 4-week blocks ending at the last week, two years back
    let blocks: Vec<Vec<&str>> = weeks.rchunks(4).take(26).filter(|c| c.len() == 4).map(|c| c.to_vec()).collect::<Vec<_>>().into_iter().rev().collect();
    // each block dated by its last week
    let spark = |m: &BTreeMap<&str, f64>| blocks.iter().map(|b| (b[3].to_string(), b.iter().map(|d| m.get(d).copied().unwrap_or(0.0)).sum())).collect();
    let (families, total, prev_total) = rows(&sums, &members, &now, prev.as_deref(), spark);
    Some(Goods {
        source: "US Surface Transportation Board, EP 724 weekly reports of the Class I railroads (carloads originated)".into(),
        unit: "carloads".into(),
        freq: "W".into(),
        periods: now.len(),
        from: now.first().cloned().unwrap_or_default(),
        to: now.last().cloned().unwrap_or_default(),
        prev_from: prev.as_ref().and_then(|p| p.first().cloned()),
        prev_to: prev.as_ref().and_then(|p| p.last().cloned()),
        total,
        prev_total,
        families,
        spark_step: "4w".into(),
    })
}

/// Months as "YYYY-MM-01" shifted by `n` months.
fn month_shift(d: &str, n: i32) -> Option<String> {
    parse_day(d).map(|x| day(crate::util::add_months(x, n)))
}

/// Canada (Statistics Canada, monthly, tonnes loaded): the last 3 months against the same 3 months a year earlier.
/// Sparklines: the last 36 months.
pub fn ca(series: &BTreeMap<u32, Pts>) -> Option<Goods> {
    let bag: Bag = series
        .iter()
        .filter_map(|(m, p)| CA_COMPONENTS.iter().find(|c| c.0 == *m).map(|c| (c.1.to_string(), p.clone())))
        .collect();
    let fam = |c: &str| CA_COMPONENTS.iter().find(|x| x.1 == c).map(|x| x.2);
    let (sums, members) = by_family(&bag, fam);
    // the months every component was published for: the last of the non-intermodal total's
    let last = series.get(&CA_NON_INTERMODAL).and_then(|p| p.last()).map(|p| p.0.clone()).or_else(|| bag.values().filter_map(|p| p.last()).map(|p| p.0.clone()).max())?;
    let now: Vec<String> = (0..3).rev().filter_map(|k| month_shift(&last, -k)).collect();
    let prev: Vec<String> = now.iter().filter_map(|d| month_shift(d, -12)).collect();
    let has_prev = sums.values().any(|m| prev.iter().any(|d| m.contains_key(d.as_str())));
    let months: Vec<String> = (0..36).rev().filter_map(|k| month_shift(&last, -k)).collect();
    let spark = |m: &BTreeMap<&str, f64>| months.iter().filter_map(|d| m.get(d.as_str()).map(|v| (d.clone(), *v))).collect();
    let (families, total, prev_total) = rows(&sums, &members, &now, has_prev.then_some(prev.as_slice()), spark);
    if families.is_empty() {
        return None;
    }
    Some(Goods {
        source: "Statistics Canada, table 23-10-0216-01 (railway carloadings, tonnes loaded in Canada)".into(),
        unit: "t".into(),
        freq: "M".into(),
        periods: now.len(),
        from: now.first().cloned().unwrap_or_default(),
        to: last,
        prev_from: has_prev.then(|| prev.first().cloned()).flatten(),
        prev_to: has_prev.then(|| prev.last().cloned()).flatten(),
        total,
        prev_total,
        families,
        spark_step: "m".into(),
    })
}

/// An EU country (Eurostat rail_go_grpgood, annual, thousand tonnes → tonnes): the last year against the year before.
/// `groups`: NST code → its series. Sparklines: every year given.
pub fn eu(groups: &BTreeMap<String, Pts>) -> Option<Goods> {
    let bag: Bag = groups
        .iter()
        .filter_map(|(code, p)| NST.iter().find(|n| n.0 == code).map(|n| (n.1.to_string(), p.iter().map(|(d, v)| (d.clone(), v * 1000.0)).collect())))
        .collect();
    let fam = |c: &str| NST.iter().find(|n| n.1 == c).map(|n| n.2);
    let (sums, members) = by_family(&bag, fam);
    let last = bag.values().filter_map(|p| p.last()).map(|p| p.0.clone()).max()?;
    let prev = month_shift(&last, -12)?;
    let has_prev = sums.values().any(|m| m.contains_key(prev.as_str()));
    let spark = |m: &BTreeMap<&str, f64>| m.iter().map(|(d, v)| (d.to_string(), *v)).collect();
    let now = [last.clone()];
    let pv = [prev.clone()];
    let (families, total, prev_total) = rows(&sums, &members, &now, has_prev.then_some(&pv[..]), spark);
    if families.is_empty() {
        return None;
    }
    Some(Goods {
        source: "Eurostat, rail_go_grpgood (goods transported by rail by NST 2007 group, tonnes)".into(),
        unit: "t".into(),
        freq: "A".into(),
        periods: 1,
        from: last.clone(),
        to: last,
        prev_from: has_prev.then(|| prev.clone()),
        prev_to: has_prev.then_some(prev),
        total,
        prev_total,
        families,
        spark_step: "a".into(),
    })
}
