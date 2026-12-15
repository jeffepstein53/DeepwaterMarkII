//! robots.txt of the sites whose article pages the reader opens (article.rs): the rules of the group naming Deepwater,
//! else of `User-agent: *`, read as Google documents them (the longest matching rule wins, Allow on a tie; `*` matches
//! anything, `$` ends the path). One request per site and day, through the app's HTTP client (paced, cached).
use dw_core::net;

/// The product token our requests carry (net::USER_AGENT), matched against `User-agent:` lines.
const AGENT: &str = "deepwater";

/// Why a page may not be fetched: the site's robots.txt closes it to programs, or answered 401 / 403 (it refuses our
/// user agent outright), or could not be read now (the page waits for a later try).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Disallowed,
    Blocked,
    Unreachable(String),
}

/// A rule: (allow, path pattern).
pub type Rule = (bool, String);

/// The rules that apply to us in a robots.txt; none = everything allowed.
pub fn rules_for_us(txt: &str) -> Vec<Rule> {
    // groups: the agents named by consecutive User-agent lines, then their rules
    let mut groups: Vec<(Vec<String>, Vec<Rule>)> = vec![];
    let mut in_agents = false;
    for line in txt.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        let Some((k, v)) = line.split_once(':') else { continue };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_string());
        match k.as_str() {
            "user-agent" => {
                if !in_agents {
                    groups.push((vec![], vec![]));
                    in_agents = true;
                }
                groups.last_mut().unwrap().0.push(v.to_ascii_lowercase());
            }
            "allow" | "disallow" => {
                in_agents = false;
                if let Some(g) = groups.last_mut() {
                    // an empty Disallow allows everything: no rule
                    if !v.is_empty() {
                        g.1.push((k == "allow", v));
                    }
                }
            }
            _ => in_agents = false,
        }
    }
    // the groups naming us (even with no rule: then nothing is closed to us), else those of *
    let names_us = |a: &String| a.starts_with(AGENT);
    if groups.iter().any(|g| g.0.iter().any(names_us)) {
        return groups.iter().filter(|g| g.0.iter().any(names_us)).flat_map(|g| g.1.clone()).collect();
    }
    groups.iter().filter(|g| g.0.iter().any(|a| a == "*")).flat_map(|g| g.1.clone()).collect()
}

/// Whether `pattern` (robots syntax: `*` anything, a final `$` the end) matches the start of `path`; the pattern's
/// length when it does (the longest match wins).
fn matches(pattern: &str, path: &str) -> Option<usize> {
    let (pat, anchored) = match pattern.strip_suffix('$') {
        Some(p) => (p, true),
        None => (pattern, false),
    };
    let parts: Vec<&str> = pat.split('*').collect();
    let mut at = 0;
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            if !path.starts_with(part) {
                return None;
            }
            at = part.len();
            continue;
        }
        if i == parts.len() - 1 && anchored {
            // the last piece must end the path
            if path.len() < at + part.len() || !path.ends_with(part) {
                return None;
            }
            return Some(pattern.len());
        }
        at += path[at..].find(part)? + part.len();
    }
    if anchored && at != path.len() {
        return None;
    }
    Some(pattern.len())
}

/// Whether the rules allow `path` (the URL's path and query).
pub fn allowed(rules: &[Rule], path: &str) -> bool {
    let mut best: Option<(usize, bool)> = None;
    for (allow, pat) in rules {
        if let Some(n) = matches(pat, path) {
            if best.map(|(m, a)| n > m || (n == m && *allow && !a)).unwrap_or(true) {
                best = Some((n, *allow));
            }
        }
    }
    best.map(|(_, a)| a).unwrap_or(true)
}

/// What a site's robots.txt said, kept a day in memory: its rules (none when it has no file: 404 …), or a refusal of
/// the file itself (401 / 403). The HTTP cache keeps a 200 only; without this a site with no robots.txt would be asked
/// for it before each page, at its pace.
#[derive(Clone)]
enum Said {
    Rules(Vec<Rule>),
    Refused,
}
/// site (scheme://host) → (until, what it said)
type Known = parking_lot::Mutex<std::collections::HashMap<String, (chrono::DateTime<chrono::Utc>, Said)>>;
fn said() -> &'static Known {
    static S: std::sync::OnceLock<Known> = std::sync::OnceLock::new();
    S.get_or_init(Default::default)
}

/// Whether the page at `url` may be fetched by us. `urgent`: a reader waits for it (ahead of the host's queue).
pub async fn check(url: &url::Url, urgent: bool) -> Result<(), Refusal> {
    let Some(host) = url.host_str() else { return Err(Refusal::Unreachable("no host".into())) };
    let site = format!("{}://{}", url.scheme(), host);
    let known = said().lock().get(&site).filter(|(until, _)| *until > chrono::Utc::now()).map(|(_, s)| s.clone());
    let s = match known {
        Some(s) => s,
        None => {
            let mut req = net::Request::get(format!("{site}/robots.txt")).ttl(86_400).max_body(512 << 10).priority(urgent);
            if !urgent {
                req = req.background("news/news-feed#covers");
            }
            let rep = net::fetch(req).await;
            let s = match rep.status {
                200..=299 if rep.error.is_empty() => Said::Rules(rules_for_us(&String::from_utf8_lossy(&rep.body))),
                401 | 403 => Said::Refused,
                // no robots.txt (404, 410 …): no rule
                400..=499 => Said::Rules(vec![]),
                _ => return Err(Refusal::Unreachable(rep.describe())),
            };
            said().lock().insert(site, (chrono::Utc::now() + chrono::Duration::days(1), s.clone()));
            s
        }
    };
    match s {
        Said::Refused => Err(Refusal::Blocked),
        Said::Rules(rules) => {
            let mut path = url.path().to_string();
            if let Some(q) = url.query() {
                path.push('?');
                path.push_str(q);
            }
            if allowed(&rules, &path) { Ok(()) } else { Err(Refusal::Disallowed) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_and_rules() {
        // MarketWatch: everything closed to programs not named
        let mw = "User-agent: *\nDisallow: /\n\nUser-agent: googlebot\nUser-agent: bingbot\nAllow: /\n";
        assert!(!allowed(&rules_for_us(mw), "/story/x-1234?mod=rss"));
        // CNBC: a group for many bots, then * with a few paths
        let cnbc = "User-agent: GPTBot\nUser-agent: ClaudeBot\nDisallow: /\n\nUser-agent: *\nDisallow: /preview/\nDisallow: /search/*\nAllow: /select/\n";
        assert!(allowed(&rules_for_us(cnbc), "/2026/12/15/wholesale-prices.html"));
        assert!(!allowed(&rules_for_us(cnbc), "/preview/abc"));
        assert!(!allowed(&rules_for_us(cnbc), "/search/?q=x"));
        // Yahoo: /m/ closed
        let y = "User-agent: *\nDisallow: /m/\nDisallow: /r/\nDisallow: /compare?*\nAllow: /compare?comps=NVDA,AMD\n";
        let r = rules_for_us(y);
        assert!(!allowed(&r, "/m/01175a71/stock-market-today.html?.tsrc=rss"));
        assert!(allowed(&r, "/markets/stocks/articles/us-equity-futures-135459774.html?.tsrc=rss"));
        assert!(allowed(&r, "/compare?comps=NVDA,AMD"), "the longer Allow wins");
        assert!(!allowed(&r, "/compare?comps=X,Y"));
        // a group naming us wins over *
        let named = "User-agent: *\nDisallow: /\n\nUser-agent: Deepwater\nDisallow: /private/\n";
        assert!(allowed(&rules_for_us(named), "/news/a"));
        assert!(!allowed(&rules_for_us(named), "/private/a"));
        // $ and *
        let ends = "User-agent: *\nDisallow: /*.pdf$\nDisallow: /*_content.en.html$\n";
        let r = rules_for_us(ends);
        assert!(!allowed(&r, "/files/report.pdf"));
        assert!(allowed(&r, "/files/report.pdf?x=1"));
        assert!(!allowed(&r, "/press/pr/x_content.en.html"));
        assert!(allowed(&r, "/press/pr/x.en.html"));
        // an empty Disallow, comments, no group for us
        assert!(allowed(&rules_for_us("User-agent: *\nDisallow:\n# Disallow: /\n"), "/a"));
        assert!(allowed(&rules_for_us("User-agent: ClaudeBot\nDisallow: /\n"), "/a"));
    }
}
