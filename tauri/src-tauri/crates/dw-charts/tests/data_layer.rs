// Port of the offline parts of tests/charts/data (store, imports, market info, providers, server rules, alerts).
// Fixtures: tests/charts/data/fixtures (the *.expected.json were written by node running the JS).
mod common;

use chrono::{NaiveDate, TimeZone, Utc};
use common::*;
use dw_charts::core::Bar;
use dw_charts::data::{alerts, api, fetch, imports, market_info, providers, store};
use serde_json::{json, Value};

fn slurp(name: &str) -> Vec<u8> {
    std::fs::read(data_fixture(name)).unwrap()
}
fn same_array(got: &[Value], want: &Value, what: &str) {
    let want = want.as_array().unwrap();
    assert_eq!(got.len(), want.len(), "{what}: length");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert!(json_same(g, w), "{what}[{i}]: {g} != {w}");
    }
}
/// Equal as QJsonValue compares: numbers by value (1 == 1.0).
fn json_same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| json_same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| json_same(v, w))),
        _ => a == b,
    }
}

// ------------------------------------------------------------------------------------------------ store

#[test]
fn store_stringify_is_json_stringify_byte_for_byte() {
    let sample = json!({
        "a": {"arr": [], "empty": {}, "nested": {"x": "q\"uote\\ \n\t\u{1} é 😀 \u{2028}"}},
        "b": [1, 2.5, -0.0, 1e21, 1.5e-7, 0.1, 123456789012.0, 1e-7, 123e-20, -42.75],
        "c": null, "d": true, "e": ""
    });
    let want = String::from_utf8(slurp("store-sample.expected.json")).unwrap();
    assert_eq!(store::stringify(&sample, 2), want);
    assert_eq!(store::stringify(&json!([1, "a", {"k": 2}]), 0), "[1,\"a\",{\"k\":2}]");
    assert_eq!(store::number_to_string(100.0), "100");
    assert_eq!(store::number_to_string(1e20), "100000000000000000000");
    assert_eq!(store::number_to_string(1e-6), "0.000001");
    assert_eq!(store::number_to_string(-1234.5678), "-1234.5678");
    assert_eq!(store::number_to_string(5e-324), "5e-324");
}

// ------------------------------------------------------------------------------------------------ imports

const T0: i64 = 1_791_984_600; // 2026-10-14 13:30 UTC

fn minute() -> Vec<Bar> {
    (0..600)
        .map(|i| {
            let c = 60000.0 + 50.0 * (i as f64 / 20.0).sin() + i as f64;
            Bar { time: T0 + i * 60, open: c - 3.0, high: c + 10.0, low: c - 10.0, close: c, volume: (1 + (i % 7)) as f64 }
        })
        .collect()
}
fn n(v: f64) -> String {
    store::number_to_string(v)
}
fn iso(t: i64) -> String {
    Utc.timestamp_opt(t, 0).unwrap().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}
fn alpaca_csv() -> String {
    let mut lines = vec!["symbol,timestamp,open,high,low,close,volume,trade_count,vwap".to_string()];
    for b in minute() {
        let ts = iso(b.time).replace('T', " ").replace(".000Z", "+00:00");
        lines.push(format!("BTC/USD,{ts},{},{},{},{},{},12,{}", n(b.open), n(b.high), n(b.low), n(b.close), n(b.volume), n(b.close)));
    }
    lines.join("\n")
}
fn err_of<T>(r: imports::IResult<T>) -> String {
    match r {
        Ok(_) => String::new(),
        Err(e) => e.message,
    }
}

#[test]
fn imports_times() {
    let t = Utc.with_ymd_and_hms(2026, 10, 14, 14, 30, 0).unwrap().timestamp() as f64;
    for s in ["2026-10-14 14:30:00", "2026-10-14T14:30:00Z", "2026-10-14T14:30:00.000Z", "2026-10-14 14:30:00+00:00", "2026-10-14T10:30:00-04:00"] {
        assert_eq!(imports::parse_time(s, ""), t, "{s}");
    }
    assert_eq!(imports::parse_time(&n(t), ""), t);
    assert_eq!(imports::parse_time(&n(t * 1000.0), ""), t);
    assert_eq!(imports::parse_time("2026.10.14", "14:30"), t);
    assert_eq!(imports::parse_time("2026-10-14", ""), Utc.with_ymd_and_hms(2026, 10, 14, 0, 0, 0).unwrap().timestamp() as f64);
    assert!(imports::parse_time("14/10/2026", "").is_nan());
    assert_eq!(imports::parse_time(&format!("{}000000", n(t)), ""), t);
    assert_eq!(imports::parse_time(&format!("{}000000000", n(t)), ""), t);
    assert_eq!(imports::parse_time("2026-13-01", ""), Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap().timestamp() as f64);
}

#[test]
fn imports_alpaca_tradingview_metatrader() {
    let p = imports::parse_bars(&alpaca_csv()).unwrap();
    assert_eq!(p.bars.len(), 600);
    assert_eq!(p.base_seconds, 60);
    let m = minute();
    let b0 = &p.bars[0];
    assert!(b0.time == m[0].time && b0.open == m[0].open && b0.high == m[0].high && b0.low == m[0].low && b0.close == m[0].close && b0.volume == m[0].volume);
    let tv: Vec<String> = m[..20].iter().map(|b| [n(b.time as f64), n(b.open), n(b.high), n(b.low), n(b.close), n(b.volume)].join(",")).collect();
    assert_eq!(imports::parse_bars(&tv.join("\n")).unwrap().bars.len(), 20);
    let mut mt = vec!["Date;Time;Open;High;Low;Close;Volume".to_string()];
    for b in &m[..20] {
        let d = iso(b.time);
        mt.push(format!("{};{};{};{};{};{};{}", d[..10].replace('-', "."), &d[11..16], n(b.open), n(b.high), n(b.low), n(b.close), n(b.volume)));
    }
    assert_eq!(imports::parse_bars(&mt.join("\n")).unwrap().bars[5].time, m[5].time);
}

#[test]
fn imports_refusals_name_the_row() {
    assert!(err_of(imports::parse_bars("time,open,high,low,close\n14/10/2026,1,2,0,1\n")).starts_with("Row 2: couldn't read the time \"14/10/2026\". Use a time like"));
    let two = alpaca_csv().replacen("\nBTC/USD,", "\nETH/USD,", 1);
    let e2 = err_of(imports::parse_bars(&two));
    assert!(e2.contains("2 symbols") && e2.contains("Import one symbol per file"), "{e2}");
    let five: Vec<&str> = alpaca_csv().leak().split('\n').take(5).collect();
    assert!(err_of(imports::parse_bars(&five.join("\n"))).contains("It needs at least 10"));
    assert!(err_of(imports::parse_bars("a,b\n1,2")).starts_with("Couldn't find the time and close columns"));
    assert_eq!(err_of(imports::parse_bars("\n# only a comment\n")), "The file is empty");
    let mut lines = vec!["time,open,high,low,close".to_string()];
    for i in 0..12 {
        lines.push(format!("{},1,2,0,{}", T0 + i * 3600, if i == 3 { "" } else if i == 4 { "x" } else { "1" }));
    }
    let p = imports::parse_bars(&lines.join("\n")).unwrap();
    assert_eq!(p.bars.len(), 10);
    assert_eq!(p.skipped, 2);
}

#[test]
fn imports_signals() {
    let s = imports::parse_signals("time,position\n2026-10-14 13:30,0\n2026-10-14 13:31,1\n2026-10-14 13:32,1\n2026-10-14 13:33,short\n2026-10-14 13:34,flat\n").unwrap();
    assert_eq!(s.rows, 5);
    assert_eq!(s.changes.iter().map(|c| c.1).collect::<Vec<_>>(), vec![0.0, 1.0, -1.0, 0.0]);
    assert!(err_of(imports::parse_signals("time,position\n2026-10-14 13:30,2\n")).starts_with("Row 2: the position \"2\" isn't one of 1 (long), 0 (flat) or -1 (short)"));
    let s = imports::parse_signals("2026-10-14,buy\n2026-10-15,SELL\n2026-10-16,\n").unwrap();
    assert_eq!(s.rows, 3);
    assert_eq!(s.changes.len(), 3);
    assert_eq!(s.changes[2].1, 0.0);
    let s = imports::Signals { rows: 3, changes: vec![(1760448600, 0.0), (1760449200, 1.0), (1760449800, -0.5)], from: 0, to: 0 };
    let src = imports::signal_indicator_source("X_1", &s, "a\r\nb.csv");
    let today = Utc::now().format("%Y-%m-%d").to_string();
    assert!(src.starts_with(&format!("// Position signal imported from a  b.csv on {today}.\n")), "{}", &src[..80]);
    assert!(src.contains("const T = [1760448600,1760449200,1760449800];\nconst P = [0,1,-0.5];\n"));
    assert!(src.contains("  name: \"Signal: X_1\",\n"));
}

#[test]
fn imports_names_labels_numbers() {
    assert_eq!(imports::clean_name("btc 1m (Alpaca).csv").unwrap(), "BTC_1M_ALPACA");
    assert_eq!(imports::clean_name("__a.b.TXT").unwrap(), "A_B");
    assert_eq!(imports::clean_name(&"x".repeat(40)).unwrap().len(), 30);
    assert_eq!(err_of(imports::clean_name("...csv")), "Give the file a name made of letters or digits");
    for (s, l) in [(60, "1m"), (7200, "2h"), (86400, "1D"), (604800, "1W"), (2592000, "1M"), (90, "90s")] {
        assert_eq!(imports::tf_label(s), l);
    }
    assert_eq!(imports::js_number(""), 0.0);
    assert_eq!(imports::js_number(" 12.5 "), 12.5);
    assert_eq!(imports::js_number("0x1F"), 31.0);
    assert_eq!(imports::js_number("1e3"), 1000.0);
    assert_eq!(imports::js_number(".5"), 0.5);
    assert_eq!(imports::js_number("5."), 5.0);
    assert!(imports::js_number("1,5").is_nan());
    assert!(imports::js_number("12abc").is_nan());
    assert!(imports::js_number("-Infinity").is_infinite());
    let rows = imports::rows_of("\u{FEFF}\"a\";\"b\",c;d\n1;2;3\n").unwrap();
    assert_eq!(rows[0], vec!["a", "\"b\",c", "d"]);
    let header: Vec<String> = ["Date", "Time", "Open", "High", "Low", "Close", "Tick Volume"].iter().map(|s| s.to_string()).collect();
    let c = imports::columns(&header);
    assert_eq!((c.time, c.time_of_day, c.close, c.volume), (0, 1, 5, -1));
}

// ------------------------------------------------------------------------------------------------ market info

#[test]
fn market_info_rss() {
    let want = read_json(&data_fixture("rss.expected.json"));
    let ct = market_info::parse_rss(&String::from_utf8(slurp("rss-cointelegraph.xml")).unwrap(), "Cointelegraph");
    same_array(&ct, &want["cointelegraph"], "cointelegraph");
    let de = market_info::parse_rss(&String::from_utf8(slurp("rss-decrypt.xml")).unwrap(), "Decrypt");
    same_array(&de, &want["decrypt"], "decrypt");
    let a = market_info::parse_rss(
        "<rss><item><title><![CDATA[A &amp;amp; B &#039;x&#39; <b>bold</b>]]></title><link>u</link></item><item><title></title></item></rss>",
        "S",
    );
    assert_eq!(a.len(), 1);
    assert_eq!(a[0]["title"], "A &amp; B 'x' bold");
    assert!(a[0]["time"].is_null());
    assert_eq!(a[0]["summary"], "");
}

#[test]
fn market_info_dates_and_numbers() {
    let p = market_info::js_date_parse;
    assert_eq!(p("Mon, 16 Nov 2026 13:31:49 +0000"), 1794835909000.0);
    assert_eq!(p("Mon, 16 Nov 2026 08:31:49 -0500"), 1794835909000.0);
    assert_eq!(p("Mon, 16 Nov 2026 13:31:49 GMT"), 1794835909000.0);
    assert_eq!(p("2026-11-16T13:31:49Z"), 1794835909000.0);
    assert_eq!(p("2026-11-16T13:31:49.000+00:00"), 1794835909000.0);
    assert_eq!(p("2026-11-16"), 1794787200000.0);
    assert!(p("").is_nan());
    assert!(p("yesterday").is_nan());
    assert_eq!(market_info::js_parse_float("1.2B"), 1.2);
    assert!(market_info::js_parse_float("--").is_nan());
    assert_eq!(market_info::js_parse_float("  -3e2x"), -300.0);
    assert_eq!(market_info::weekdays(5, NaiveDate::from_ymd_opt(2026, 11, 13)), vec!["2026-11-13", "2026-11-16", "2026-11-17", "2026-11-18", "2026-11-19"]);
    assert_eq!(market_info::weekdays(1, NaiveDate::from_ymd_opt(2026, 11, 14)), vec!["2026-11-16"]);
}

#[test]
fn market_info_earnings_dividends_news() {
    let day: Value = serde_json::from_slice(&slurp("nasdaq-earnings-day.json")).unwrap();
    same_array(&market_info::earnings_rows(&day, "2026-11-17"), &read_json(&data_fixture("nasdaq-earnings-day.expected.json")), "earnings");
    assert!(market_info::earnings_rows(&json!({"data": {"rows": null}}), "x").is_empty());
    let d = market_info::dividend_rows(
        &json!({"data":{"calendar":{"rows":[{"companyName":"Apple","symbol":"AAPL","dividend_Ex_Date":"11/12/2026","payment_Date":"11/16/2026","record_Date":"11/12/2026","dividend_Rate":0.27,"indicated_Annual_Dividend":1.08}]}}}),
        "2026-11-12",
    );
    assert_eq!(d.len(), 1);
    assert!(json_same(
        &d[0],
        &json!({"date": "2026-11-12", "symbol": "US:AAPL", "ticker": "AAPL", "name": "Apple", "exDate": "11/12/2026", "payDate": "11/16/2026", "recordDate": "11/12/2026", "amount": 0.27, "annual": 1.08})
    ));
    let news: Value = serde_json::from_slice(&slurp("nasdaq-news-aapl.json")).unwrap();
    // "Nov 15, 2026" is read in local time (as JavaScript's Date.parse): the expected file was written in Paris (CET in
    // November), so its times move by the difference between this machine's zone and Paris's
    let mut want_news = read_json(&data_fixture("nasdaq-news-aapl.expected.json"));
    for v in want_news.as_array_mut().unwrap() {
        if let Some(t) = v["time"].as_i64() {
            let paris = chrono::DateTime::from_timestamp_millis(t).unwrap().naive_utc() + chrono::Duration::hours(1);
            let local = chrono::Local.from_local_datetime(&paris).earliest().unwrap().timestamp_millis();
            v["time"] = json!(local);
        }
    }
    same_array(&market_info::nasdaq_news_rows(&news), &want_news, "news");
    for (t, b) in [("BTCUSDT", "BTC"), ("ETH-USD", "ETH"), ("SOLUSDT.P", "SOL"), ("XBTUSD", "BTC"), ("USDT", "BTC")] {
        assert_eq!(market_info::coin_base(t), b);
    }
    let want = read_json(&data_fixture("rss.expected.json"));
    let mut all: Vec<Value> = want["cointelegraph"].as_array().unwrap().clone();
    all.extend(want["decrypt"].as_array().unwrap().iter().cloned());
    let zzz = market_info::crypto_headlines("ZZZQ", &all);
    assert_eq!(zzz["note"], "Few headlines mention ZZZQ right now, so these are the latest crypto headlines");
    assert_eq!(zzz["items"].as_array().unwrap().len(), all.len().min(30));
}

#[test]
fn market_info_financials() {
    let aapl = providers::Symbol { id: "US:AAPL".into(), exchange: "US".into(), ticker: "AAPL".into() };
    let got = market_info::financials_from(&aapl, "annual", &slurp("nasdaq-financials-aapl.json"), &slurp("nasdaq-summary-aapl.json"), &slurp("nasdaq-earnings-date-aapl.json"))
        .unwrap_or_else(|e| panic!("{}", e.message));
    let want = read_json(&data_fixture("nasdaq-financials-aapl.expected.json"));
    for (k, w) in want.as_object().unwrap() {
        assert!(json_same(&got[k], w), "financials.{k} differs: {} vs {w}", got[k]);
    }
    assert_eq!(got.as_object().unwrap().len(), want.as_object().unwrap().len());
    assert_eq!(got["stats"][0]["label"], "Exchange");
    let spy = providers::Symbol { id: "US:SPY".into(), exchange: "US".into(), ticker: "SPY".into() };
    let none = market_info::financials_from(&spy, "annual", b"", b"", b"").err().unwrap();
    assert_eq!(none.status, 404);
    assert_eq!(none.message, "Nasdaq has no financials for SPY (ETFs and funds don't file them).");
    assert_eq!(market_info::json_keys_in_order(br#"{"b":1,"10":2,"a":{"z":1,"y":2},"2":3}"#, &[]), vec!["2", "10", "b", "a"]);
    assert_eq!(market_info::json_keys_in_order(br#"{"b":1,"a":{"z":[1,{"q":2}],"y":"}\""}}"#, &["a"]), vec!["z", "y"]);
}

// ------------------------------------------------------------------------------------------------ providers, fetch

#[test]
fn providers_spread_kind_ny_time() {
    assert!(providers::parse_spread("EUR/USD").is_none());
    assert!(providers::parse_spread("SOL/USDT").is_none());
    let s = providers::parse_spread("btcusdt/ethusdt").unwrap();
    assert_eq!((s.a.as_str(), s.op.as_str(), s.b.as_str()), ("BTCUSDT", "/", "ETHUSDT"));
    assert_eq!(providers::parse_spread("AAPL - MSFT").unwrap().op, "-");
    assert!(providers::parse_spread("BRK-B").is_none());
    let c = providers::parse_spread("SPREAD:US:SPY * 2").unwrap();
    assert_eq!((c.a.as_str(), c.b.as_str()), ("US:SPY", "2"));
    assert_eq!(providers::kind_of("BINANCE:BTCUSDT"), "crypto");
    assert_eq!(providers::kind_of("FX:EURUSD"), "fx");
    assert_eq!(providers::kind_of("US:AAPL"), "stock");
    assert_eq!(providers::kind_of("CME:NQ1!"), "global");
    assert_eq!(fetch::iso_ms(0), "1970-01-01T00:00:00.000Z");
    assert_eq!(fetch::encode_uri_component("btc|stocks ^(x)!"), "btc%7Cstocks%20%5E(x)!");
    assert_eq!(fetch::form_encode(&[("a", "x y*~".to_string()), ("b", "1/2".to_string())]), "a=x+y*%7E&b=1%2F2");
    assert_eq!(fetch::parse_iso_ms("2026-10-14T12:00:00.000000000Z"), 1791979200000.0);
    assert_eq!(fetch::parse_iso_ms("2026-10-14T08:00:00-04:00"), 1791979200000.0);
    let ms = |s: &str| fetch::parse_iso_ms(s) as i64;
    assert_eq!(providers::ny_wall_to_utc(ms("2026-07-01T09:30:00Z")), ms("2026-07-01T13:30:00Z"));
    assert_eq!(providers::ny_wall_to_utc(ms("2026-01-05T09:30:00Z")), ms("2026-01-05T14:30:00Z"));
}

// ------------------------------------------------------------------------------------------------ local API rules, alerts

#[test]
fn api_requests_allowed_and_port() {
    assert!(api::allowed("127.0.0.1:3777", "GET", "", None, ""));
    assert!(api::allowed("localhost:3777", "POST", "1", Some("http://localhost:3777"), "same-origin"));
    assert!(!api::allowed("localhost:3777", "POST", "", None, ""), "writes need the app header");
    assert!(!api::allowed("evil.com", "GET", "", None, ""), "DNS rebinding");
    assert!(!api::allowed("127.0.0.1:3777", "GET", "", Some("null"), ""), "opaque Origin");
    assert!(!api::allowed("127.0.0.1:3777", "GET", "", Some("http://evil.com"), ""));
    assert!(!api::allowed("127.0.0.1:3777", "GET", "", None, "cross-site"), "audit S5");
    assert!(api::allowed("[::1]:3777", "GET", "", None, ""));
    assert_eq!(api::env_port(""), 3777);
    assert_eq!(api::env_port("0"), 3777);
    assert_eq!(api::env_port("4000"), 4000);
    assert_eq!(api::env_port("abc"), 3777);
    assert_eq!(api::env_port("70000"), -1);
    assert_eq!(api::env_port("12.5"), -1);
}

#[test]
fn alerts_validate_and_describe() {
    let ok = json!({"symbol": "BINANCE:BTCUSDT", "tf": "1h", "conditions": [{"left": "close", "op": ">", "right": 1}]});
    assert!(alerts::validate(ok.as_object().unwrap()).is_none());
    let bad_op = json!({"symbol": "BINANCE:BTCUSDT", "tf": "1h", "left": "close", "op": "=>", "right": 1});
    assert!(alerts::validate(bad_op.as_object().unwrap()).is_some());
    let six = json!({"symbol": "BINANCE:BTCUSDT", "tf": "1h", "conditions": (0..6).map(|_| json!({"left": "close", "op": ">", "right": 1})).collect::<Vec<_>>()});
    assert!(alerts::validate(six.as_object().unwrap()).is_some(), "five conditions at most");
    let none = json!({"tf": "1h", "left": "close", "op": ">", "right": 1});
    assert!(alerts::validate(none.as_object().unwrap()).is_some(), "a symbol or a watchlist");
    let d = alerts::describe(ok.as_object().unwrap(), None);
    assert!(d.contains("BINANCE:BTCUSDT") || d.contains("close"), "{d}");
    assert_eq!(alerts::conditions_of(bad_op.as_object().unwrap()).len(), 1);
}
