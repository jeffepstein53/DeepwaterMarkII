//! Ports of tests/charts/core/orderbook_tests.cpp (the local book and Binance's synchronisation, the simulated
//! exchange), depth_tests.cpp (the column sampler), heatmapstore_tests.cpp (codes, records, hourly files, pruning),
//! heatmaprender_tests.cpp (contrast, colours, pixel codes), audit_batch3_tests.cpp D13 (heatmap files) and
//! futuresdata_tests.cpp (forceOrder, lining up with bars, brackets).
//!
//! Not ported because the Rust book has no such parts: the fixed price window with far levels and recentring
//! (OrderBook is a BTreeMap per side here), the allocation counts, the lock-free SPSC ring (channels instead).
mod common;
use common::*;
use dw_charts::core::flow::heatmap::*;
use dw_charts::core::flow::liq_calibration::parse_force_order;
use dw_charts::core::flow::liquidation::{align, binance_brackets};
use dw_charts::core::flow::ticks::Decimal;
use dw_charts::data::depth::{self, Writer};
use dw_charts::data::flow::{FlowMarket, Venue};
use std::collections::BTreeMap;

fn lv(ticks: i64, qty: f64) -> BookLevel {
    BookLevel { ticks, qty }
}
fn ev(first: i64, last: i64, bids: Vec<BookLevel>, asks: Vec<BookLevel>, prev: i64) -> DepthDiff {
    DepthDiff { first, last, prev, event_ms: 0, bids, asks }
}
fn all(b: &OrderBook, bid: bool) -> Vec<(i64, f64)> {
    let m = if bid { &b.bids } else { &b.asks };
    m.iter().map(|(t, q)| (*t, *q)).collect()
}
fn qty(b: &OrderBook, bid: bool, t: i64) -> f64 {
    *(if bid { &b.bids } else { &b.asks }).get(&t).unwrap_or(&0.0)
}

// ------------------------------------------------------------------------------------------------ book

#[test]
fn orderbook_add_change_remove_at_0_remove_an_unknown_level_best_bid_and_ask() {
    let mut b = OrderBook::default();
    b.set(true, 998, 2.0);
    b.set(true, 999, 1.0);
    b.set(false, 1001, 3.0);
    b.set(false, 1003, 4.0);
    assert_eq!(b.best_bid(), Some(999));
    assert_eq!(b.best_ask(), Some(1001));
    assert_eq!(qty(&b, true, 998), 2.0);
    b.set(true, 998, 5.0); // a quantity is absolute
    assert_eq!(qty(&b, true, 998), 5.0);
    assert_eq!(b.bids.len(), 2);
    b.set(true, 999, 0.0); // removing the best: the next one becomes best
    assert_eq!(b.best_bid(), Some(998));
    assert_eq!(b.bids.len(), 1);
    b.set(false, 1500, 0.0); // unknown level: nothing happens
    assert_eq!(b.asks.len(), 2);
    b.set(false, 1001, 0.0);
    assert_eq!(b.best_ask(), Some(1003));
    assert!(!b.crossed());
    b.set(true, 1003, 1.0);
    assert!(b.crossed());
    b.set(true, 1003, 0.0);
    b.set(true, 998, 0.0);
    assert!(b.best_bid().is_none());
}

#[test]
fn orderbook_equals_a_map_reference_over_200000_random_updates() {
    let mut rng = TestRng(21);
    let mut b = OrderBook::default();
    let mut rf: [BTreeMap<i64, f64>; 2] = [BTreeMap::new(), BTreeMap::new()];
    let mut mid: i64 = 100000;
    for i in 0..200000 {
        if i % 5000 == 0 {
            mid += (rng.next_u32() % 2001) as i64 - 1000; // the price moves far now and then
        }
        let s = (rng.next_u32() % 2) as usize;
        let dist = if rng.next_u32() % 10 > 0 { 1 + (rng.next_u32() % 100) as i64 } else { 1 + (rng.next_u32() % 5000) as i64 };
        let t = if s == 0 { mid - dist } else { mid + dist };
        let q = if rng.next_u32() % 3 > 0 { (1 + rng.next_u32() % 1000) as f64 / 8.0 } else { 0.0 };
        b.set(s == 0, t, q);
        if q > 0.0 {
            rf[s].insert(t, q);
        } else {
            rf[s].remove(&t);
        }
        if i % 101 == 0 {
            for k in 0..2 {
                let want: Vec<(i64, f64)> = rf[k].iter().map(|(a, b)| (*a, *b)).collect();
                assert_eq!(all(&b, k == 0), want);
                if !rf[k].is_empty() {
                    let best = if k == 0 { b.best_bid() } else { b.best_ask() };
                    assert_eq!(best, Some(if k == 0 { *rf[k].keys().next_back().unwrap() } else { *rf[k].keys().next().unwrap() }));
                }
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------ sync

#[test]
fn booksync_spot_buffer_snapshot_too_old_drop_old_then_continuity_a_hole_asks_for_a_resync() {
    let mut book = OrderBook::default();
    let mut sync = BookSync::new(false);
    assert_eq!(sync.on_event(ev(101, 105, vec![lv(990, 1.0)], vec![], -1), &mut book), SyncResult::Buffered);
    assert_eq!(sync.on_event(ev(106, 110, vec![lv(991, 2.0)], vec![lv(1010, 5.0)], -1), &mut book), SyncResult::Buffered);
    assert_eq!(sync.on_event(ev(111, 115, vec![], vec![lv(1011, 6.0)], -1), &mut book), SyncResult::Buffered);
    // lastUpdateId 100 < the first buffered U (101): another snapshot (Binance's rule, even if 101 follows 100)
    assert_eq!(sync.on_snapshot(100, &[lv(980, 9.0)], &[lv(1020, 9.0)], &mut book), SyncResult::SnapshotTooOld);
    assert!(!sync.synced);
    // lastUpdateId 107: event 101-105 is already in it (dropped), 106-110 contains 108 = L + 1 (applied), then 111-115
    assert_eq!(sync.on_snapshot(107, &[lv(980, 9.0), lv(990, 7.0)], &[lv(1020, 9.0)], &mut book), SyncResult::Synced);
    assert_eq!(qty(&book, true, 990), 7.0); // not 1: event 101-105 was older than the snapshot
    assert_eq!(qty(&book, true, 991), 2.0);
    assert_eq!(book.best_ask(), Some(1010));
    assert_eq!(sync.on_event(ev(116, 120, vec![lv(990, 0.0)], vec![], -1), &mut book), SyncResult::Applied); // the last id was 115
    assert_eq!(qty(&book, true, 990), 0.0);
    assert_eq!(sync.on_event(ev(110, 118, vec![lv(995, 1.0)], vec![], -1), &mut book), SyncResult::Ignored); // already in the book
    assert_eq!(sync.on_event(ev(122, 130, vec![lv(995, 1.0)], vec![], -1), &mut book), SyncResult::Gap); // exactly one id (121) missing
    assert!(!sync.synced);
    assert!(book.best_bid().is_none());
    assert_eq!(sync.gaps, 1);
}

#[test]
fn booksync_futures_drop_old_first_event_contains_l_then_pu_is_the_previous_u() {
    let mut book = OrderBook::default();
    let mut sync = BookSync::new(true);
    sync.on_event(ev(190, 195, vec![lv(990, 1.0)], vec![], 189), &mut book);
    sync.on_event(ev(196, 205, vec![lv(991, 2.0)], vec![], 195), &mut book);
    sync.on_event(ev(206, 210, vec![], vec![lv(1010, 3.0)], 205), &mut book);
    assert_eq!(sync.on_snapshot(200, &[lv(980, 9.0)], &[lv(1020, 9.0)], &mut book), SyncResult::Synced);
    assert_eq!(qty(&book, true, 990), 0.0); // 190-195 dropped (u < 200)
    assert_eq!(qty(&book, true, 991), 2.0);
    assert_eq!(sync.on_event(ev(211, 215, vec![], vec![], 210), &mut book), SyncResult::Applied); // the last id was 210
    assert_eq!(sync.on_event(ev(220, 225, vec![], vec![], 218), &mut book), SyncResult::Gap); // pu 218 ≠ 215
    // the first event applied must contain lastUpdateId: an event ending exactly at it (296-300) does, and the stream
    // goes on from there
    let mut b2 = OrderBook::default();
    let mut s2 = BookSync::new(true);
    s2.on_event(ev(290, 295, vec![], vec![], 289), &mut b2);
    s2.on_event(ev(296, 300, vec![lv(985, 4.0)], vec![], 295), &mut b2);
    assert_eq!(s2.on_snapshot(300, &[lv(980, 1.0)], &[lv(1020, 1.0)], &mut b2), SyncResult::Synced);
    assert_eq!(qty(&b2, true, 985), 4.0);
    assert_eq!(s2.on_event(ev(301, 305, vec![], vec![], 300), &mut b2), SyncResult::Applied);
    // …but when that event never arrived, the next one (301-305) does not contain 300: resync
    let mut b3 = OrderBook::default();
    let mut s3 = BookSync::new(true);
    s3.on_event(ev(290, 295, vec![], vec![], 289), &mut b3);
    assert_eq!(s3.on_snapshot(300, &[lv(980, 1.0)], &[lv(1020, 1.0)], &mut b3), SyncResult::Synced); // 290-295 dropped
    assert_eq!(s3.on_event(ev(301, 305, vec![], vec![], 300), &mut b3), SyncResult::Gap);
}

#[test]
#[ignore = "bug: futures BookSync::on_snapshot never answers SnapshotTooOld (Qt does, orderbook_tests.cpp:181): a snapshot older than the first buffered event is applied, then the buffered event is a Gap (counted, buffer cleared) — dw-charts core/flow/heatmap.rs, charts owner"]
fn booksync_futures_a_snapshot_older_than_the_first_buffered_event_asks_for_another_one() {
    let mut book = OrderBook::default();
    let mut sync = BookSync::new(true);
    sync.on_event(ev(301, 305, vec![], vec![], 299), &mut book);
    assert_eq!(sync.on_snapshot(300, &[lv(980, 1.0)], &[lv(1020, 1.0)], &mut book), SyncResult::SnapshotTooOld);
}

#[test]
fn booksync_a_crossed_book_is_wrong_resync() {
    let mut book = OrderBook::default();
    let mut sync = BookSync::new(false);
    assert_eq!(sync.on_snapshot(10, &[lv(999, 1.0)], &[lv(1001, 1.0)], &mut book), SyncResult::Synced);
    assert_eq!(sync.on_event(ev(11, 11, vec![lv(1005, 1.0)], vec![], -1), &mut book), SyncResult::Gap); // a bid above the best ask
    assert_eq!(sync.gaps, 1);
}

// The exchange as the documentation describes it: single updates with consecutive ids, grouped into stream events
// (each lists the FINAL quantity of every level it touched); a snapshot is the book at some update id, usually in the
// middle of an event. Whatever the moment of the snapshot, the synced book must equal the exchange's.
#[test]
fn booksync_simulated_exchange_snapshot_at_any_moment_both_venues_the_local_book_equals_the_exchanges() {
    struct Up {
        id: i64,
        side: usize,
        t: i64,
        q: f64,
    }
    for futures in [false, true] {
        let (mut bad, mut synced) = (0, 0);
        for round in 0..300u64 {
            let mut rng = TestRng(1000 + round);
            let mut id = 1000i64;
            let mut ups: Vec<Up> = vec![];
            let mut events: Vec<(usize, usize)> = vec![];
            for _ in 0..40 {
                let first = ups.len();
                let n = 1 + rng.next_u32() % 6;
                for _ in 0..n {
                    let s = (rng.next_u32() % 2) as usize;
                    let t = if s == 0 { 990 - (rng.next_u32() % 20) as i64 } else { 1010 + (rng.next_u32() % 20) as i64 };
                    id += 1;
                    let q = if rng.next_u32() % 3 > 0 { (1 + rng.next_u32() % 9) as f64 } else { 0.0 };
                    ups.push(Up { id, side: s, t, q });
                }
                events.push((first, ups.len() - 1));
            }
            let book_upto = |upto: usize| {
                let mut m: [BTreeMap<i64, f64>; 2] = [BTreeMap::new(), BTreeMap::new()];
                for u in &ups[..=upto] {
                    if u.q > 0.0 {
                        m[u.side].insert(u.t, u.q);
                    } else {
                        m[u.side].remove(&u.t);
                    }
                }
                m
            };
            // snapshot at a random update (inside some event), taken after the stream opened
            let cut = 3 + (rng.next_u32() as usize) % (ups.len() - 6);
            let snap = book_upto(cut);
            let ex = book_upto(ups.len() - 1);
            let event_of = |k: usize| {
                let (a, z) = events[k];
                let mut fin: [BTreeMap<i64, f64>; 2] = [BTreeMap::new(), BTreeMap::new()];
                for u in &ups[a..=z] {
                    fin[u.side].insert(u.t, u.q);
                }
                let first = ups[a].id;
                ev(
                    first,
                    ups[z].id,
                    fin[0].iter().map(|(t, q)| lv(*t, *q)).collect(),
                    fin[1].iter().map(|(t, q)| lv(*t, *q)).collect(),
                    if k > 0 { ups[events[k - 1].1].id } else { first - 1 },
                )
            };
            let levels = |m: &BTreeMap<i64, f64>| m.iter().map(|(t, q)| lv(*t, *q)).collect::<Vec<_>>();
            let mut book = OrderBook::default();
            let mut sync = BookSync::new(futures);
            // the snapshot answer arrives while some events are already buffered (the first ones before it)
            let arrived_before = events.len().min(1 + (rng.next_u32() % 10) as usize);
            let mut k = 0;
            while k < arrived_before {
                sync.on_event(event_of(k), &mut book);
                k += 1;
            }
            let r = sync.on_snapshot(ups[cut].id, &levels(&snap[0]), &levels(&snap[1]), &mut book);
            if r == SyncResult::SnapshotTooOld {
                // as the client would: a newer snapshot (the exchange's book after everything buffered so far)
                let upto = events[k - 1].1;
                let s2 = book_upto(upto);
                sync.on_snapshot(ups[upto].id, &levels(&s2[0]), &levels(&s2[1]), &mut book);
            }
            while k < events.len() {
                sync.on_event(event_of(k), &mut book);
                k += 1;
            }
            if sync.synced {
                synced += 1;
                for s in 0..2 {
                    let want: Vec<(i64, f64)> = ex[s].iter().map(|(a, b)| (*a, *b)).collect();
                    if all(&book, s == 0) != want {
                        bad += 1;
                    }
                }
            } else if !futures {
                bad += 1; // spot never needs a resync here
            }
        }
        assert_eq!(bad, 0, "futures {futures}");
        assert_eq!(synced, 300, "futures {futures}"); // the snapshot always lands inside a buffered or later event
    }
}

// ------------------------------------------------------------------------------------------------ sampler

#[test]
fn depth_sampler_rows_around_the_mid_bids_and_asks_summed_band_kept_until_the_price_leaves_it() {
    let mut b = OrderBook::default();
    b.set(true, 99995, 1.0);
    b.set(true, 99990, 2.0); // same row as 99995 with 10-tick rows
    b.set(false, 100005, 4.0);
    b.set(false, 100100, 5.0);
    b.set(false, 200000, 7.0); // outside the band: not in the column
    let mut s = DepthSampler::default();
    s.fixed_rows = 10;
    let c = s.sample(&b, true, 5000);
    // mid 100000 → base = 100000 − 256 · 10 = 97440; 99995 and 99990 → row 255; 100005 → 256; 100100 → 266
    assert_eq!(c.base_ticks, 97440);
    assert_eq!(c.row_ticks, 10);
    assert_eq!(c.time_ms, 5000);
    assert_eq!(c.codes[255], encode_qty(3.0));
    assert_eq!(c.codes[256], encode_qty(4.0));
    assert_eq!(c.codes[266], encode_qty(5.0));
    let total: f64 = c.codes.iter().map(|&x| decode_qty(x)).sum();
    assert!((total - 12.0).abs() < 12.0 * 7e-4);
    assert_eq!(c.codes.iter().filter(|&&x| x != 0).count(), 3);
    assert_eq!((c.best_bid, c.best_ask, c.flags), (99995, 100005, 0));
    // the price moves inside the middle half (97440 + 1280 … 97440 + 3840): same band
    b.set(true, 99995, 0.0);
    b.set(true, 99990, 0.0);
    b.set(false, 100005, 0.0);
    b.set(true, 101000, 1.0);
    b.set(false, 101010, 1.0);
    assert_eq!(s.sample(&b, true, 5100).base_ticks, 97440);
    // …and out of it (mid 102005 ≥ 97440 + 3840): the band re-anchors around it
    b.set(true, 102000, 1.0);
    b.set(false, 102010, 1.0);
    b.set(true, 101000, 0.0);
    b.set(false, 101010, 0.0);
    b.set(false, 100100, 0.0);
    let c = s.sample(&b, true, 5200);
    assert_eq!(c.base_ticks, 102000 - 2560);
    assert!(c.flags & REANCHORED != 0);
    // not synced: a Missing column, no quantities
    let c = s.sample(&b, false, 5300);
    assert!(c.flags & MISSING != 0);
    assert_eq!(c.codes[256], 0);
    assert_eq!(c.best_bid, 0);
}

#[test]
fn depth_sampler_auto_rows_about_2e_5_of_the_price_rounded_to_1_2_5_ticks() {
    assert_eq!(DepthSampler::auto_row_ticks(6300000), 100); // BTCUSDT spot, 0.01 tick: $1 rows
    assert_eq!(DepthSampler::auto_row_ticks(630000), 10); // BTCUSDT perpetual, 0.1 tick: $1 rows
    assert_eq!(DepthSampler::auto_row_ticks(1000), 1);
    assert_eq!(DepthSampler::auto_row_ticks(175000), 5); // ETHUSDT 1750.00: 3.5 ticks → 5
}

// ------------------------------------------------------------------------------------------------ codes and records

fn rand_rec(t: i64, rng: &mut TestRng) -> Record {
    let base = 6300000 + (rng.next_u32() % 1000) as i64;
    let mut r = Record { time_ms: t, base_ticks: base, best_bid: base + 25600, best_ask: base + 25601, row_ticks: 100, flags: if rng.next_u32() % 10 == 0 { MISSING } else { 0 }, codes: [0; ROWS] };
    for c in r.codes.iter_mut() {
        *c = if rng.next_u32() % 3 > 0 { (rng.next_u32() % 65536) as u16 } else { 0 };
    }
    r
}
fn bytes(r: &Record) -> Vec<u8> {
    let mut b = vec![0u8; RECORD_BYTES];
    r.to_bytes(&mut b);
    b
}

#[test]
fn heatmap_codes_0_stays_0_every_quantity_within_0_07_pct_codes_ascend_re_encoding_is_exact() {
    assert_eq!(encode_qty(0.0), 0);
    assert_eq!(encode_qty(-1.0), 0);
    assert_eq!(decode_qty(0), 0.0);
    let mut rng = TestRng(3);
    let (mut worst, mut exact) = (0f64, true);
    for _ in 0..200000 {
        let q = ((rng.next_u32() % 60000) as f64 / 1000.0 - 26.0).exp2(); // 1.5e-8 … 7e9
        let c = encode_qty(q);
        worst = worst.max((decode_qty(c) - q).abs() / q);
        exact = exact && encode_qty(decode_qty(c)) == c;
    }
    let (mut ascending, mut prev, mut q) = (true, 0u16, 1e-8);
    while q < 1e9 {
        let c = encode_qty(q);
        ascending = ascending && c >= prev;
        prev = c;
        q *= 1.01;
    }
    assert!(worst <= 0.00068, "{worst}");
    assert!(exact);
    assert!(ascending);
    assert_eq!(encode_qty(1e-12), 1); // below the smallest step: the smallest non-zero code
    assert_eq!(encode_qty(1e60), 65535); // beyond the range: the largest
}

#[test]
fn heatmap_records_bytes_round_trip_exactly() {
    let mut rng = TestRng(5);
    for k in 0..100 {
        let r = rand_rec(1795000000000 + k * 1000, &mut rng);
        assert_eq!(bytes(&Record::from_bytes(&bytes(&r))), bytes(&r));
    }
}

// ------------------------------------------------------------------------------------------------ files

fn market() -> FlowMarket {
    FlowMarket { venue: Venue::BinanceSpot, symbol: "BTCUSDT".into() }
}
fn cent() -> Decimal {
    Decimal { mant: 1, exp: -2, ok: true }
}
fn dwhm_files(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".dwhm")).collect();
    v.sort();
    v
}
fn records_in(path: &std::path::Path) -> Vec<Record> {
    let b = std::fs::read(path).unwrap();
    b[depth::HEADER..].chunks_exact(RECORD_BYTES).map(Record::from_bytes).collect()
}

#[test]
fn heatmap_files_write_two_hours_read_back_identical_the_hour_starts_a_new_file_a_cut_record_is_ignored() {
    let dir = temp_dir("hm-files").join("spot-BTCUSDT");
    let mut rng = TestRng(9);
    let mut wrote = vec![];
    let t0 = 1795000000000 - 1795000000000 % 3600000 + 3600000 - 30000; // 30 s before a whole hour
    let head = depth::header(&market(), &cent(), 1000);
    {
        let mut w = Writer::new(dir.clone(), head);
        for k in 0..60 {
            wrote.push(rand_rec(t0 + k * 1000, &mut rng));
            w.append(wrote.last().unwrap());
        }
    }
    let files = dwhm_files(&dir);
    assert_eq!(files.len(), 2);
    assert_eq!(files[1], depth::file_name(t0 + 30000));
    let first = std::fs::read(dir.join(&files[0])).unwrap();
    assert_eq!(&first[..8], b"DWHEATM1");
    assert_eq!(&first[30..37], b"BTCUSDT");
    assert_eq!(i64::from_le_bytes(first[20..28].try_into().unwrap()), 1); // tick 1e-2
    assert_eq!(first[28] as i8, -2);
    assert_eq!(u32::from_le_bytes(first[16..20].try_into().unwrap()), 1000);
    assert_eq!(records_in(&dir.join(&files[0])).len(), 30);
    let all = depth::load_range(&dir, t0 - 7 * 86_400_000, t0 + 7 * 86_400_000, None); // (it walks the hours: a bounded range)
    assert_eq!(all.len(), 60);
    assert!(all.iter().zip(&wrote).all(|(a, b)| bytes(a) == bytes(b)));
    let part = depth::load_range(&dir, t0 + 10000, t0 + 40000, None); // across the hour
    assert_eq!(part.len(), 30);
    assert_eq!(part[0].time_ms, t0 + 10000);
    // a crash in the middle of a record: the reader counts whole records only; the writer cuts it before appending
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().append(true).open(dir.join(&files[1])).unwrap();
        f.write_all(b"partial").unwrap();
    }
    assert_eq!(depth::load_range(&dir, t0 + 30000, t0 + 3600000, None).len(), 30);
    {
        let mut w = Writer::new(dir.clone(), head);
        w.append(&rand_rec(t0 + 60000, &mut rng));
    }
    let after = records_in(&dir.join(&files[1]));
    assert_eq!(after.len(), 31);
    assert_eq!(after[30].time_ms, t0 + 60000);
    assert_eq!((std::fs::metadata(dir.join(&files[1])).unwrap().len() as usize - depth::HEADER) % RECORD_BYTES, 0);
}

#[test]
fn heatmap_files_other_files_are_refused_old_hours_are_deleted_by_name() {
    let tmp = temp_dir("hm-refused");
    let t = 1795000000000 - 1795000000000 % 3600000;
    std::fs::write(tmp.join(depth::file_name(t)), vec![b'x'; 64 + RECORD_BYTES]).unwrap();
    assert!(depth::load_range(&tmp, t, t + 3600000, None).is_empty());
    let mut h = vec![0u8; 64];
    h[..8].copy_from_slice(b"DWHEATM1");
    h[8] = 9; // version 9 with another record size
    h.extend(vec![0u8; 100]);
    std::fs::write(tmp.join(depth::file_name(t)), h).unwrap();
    assert!(depth::load_range(&tmp, t, t + 3600000, None).is_empty());
    let dir = tmp.join("d");
    std::fs::create_dir_all(&dir).unwrap();
    for n in ["2026-11-01T10.dwhm", "2026-11-17T23.dwhm", "2026-11-18T05.dwhm", "notes.txt"] {
        std::fs::write(dir.join(n), b"").unwrap();
    }
    let now = chrono::DateTime::parse_from_rfc3339("2026-11-18T12:00:00Z").unwrap().timestamp_millis();
    assert_eq!(depth::prune(&dir, 7, now), 1); // only 2026-11-01
    assert!(dir.join("2026-11-17T23.dwhm").exists());
    assert!(dir.join("notes.txt").exists());
}

fn small_rec(t: i64) -> Record {
    let mut r = Record { time_ms: t, base_ticks: 1000, best_bid: 1005, best_ask: 1006, row_ticks: 1, flags: 0, codes: [0; ROWS] };
    r.codes[3] = 700;
    r
}

// audit D13 (audit_batch3_tests.cpp): the exchange changed the tick: the hour's file is not appended to; it stays,
// under another name; records of another tick are left out when read with today's.
#[test]
fn audit_d13_a_heatmap_file_of_another_header_is_moved_aside_and_another_ticks_records_are_left_out() {
    let dir = temp_dir("hm-d13").join("spot-TEST");
    let t0 = 1795000000000 - 1795000000000 % 3600000;
    let m = FlowMarket { venue: Venue::BinanceSpot, symbol: "TEST".into() };
    let (h1, h2) = (depth::header(&m, &cent(), 1000), depth::header(&m, &Decimal { mant: 1, exp: -1, ok: true }, 1000));
    {
        let mut a = Writer::new(dir.clone(), h1);
        a.append(&small_rec(t0));
        a.flush();
    }
    {
        let mut b = Writer::new(dir.clone(), h1);
        b.append(&small_rec(t0 + 1000));
    }
    assert_eq!(depth::load_range(&dir, t0, t0 + 3600000, None).len(), 2);
    {
        let mut w = Writer::new(dir.clone(), h2);
        w.append(&small_rec(t0 + 2000));
    }
    let files = dwhm_files(&dir);
    assert_eq!(files.len(), 2);
    assert!(files[0].ends_with("-1.dwhm"), "{files:?}");
    // read with today's tick: only today's tick's records
    assert_eq!(depth::load_range(&dir, t0, t0 + 3600000, Some(&h2)).len(), 1);
    // a file that isn't a heatmap file at all is moved aside too, never appended to
    std::fs::write(dir.join(depth::file_name(t0 + 3600000)), vec![b'x'; 200]).unwrap();
    {
        let mut w = Writer::new(dir.clone(), h2);
        w.append(&small_rec(t0 + 3600000));
    }
    assert_eq!(depth::load_range(&dir, t0 + 3600000, t0 + 7200000, Some(&h2)).len(), 1);
}

#[test]
#[ignore = "bug: data/depth.rs load_range reads only <hour>.dwhm, never the <hour>-N.dwhm files a tick change moved aside (Qt loadRange reads them: audit_batch3_tests.cpp:197-199), so that hour's earlier records vanish from the history — charts owner"]
fn audit_d13_records_moved_aside_by_a_tick_change_are_still_read() {
    let dir = temp_dir("hm-d13b").join("spot-TEST");
    let t0 = 1795000000000 - 1795000000000 % 3600000;
    let m = FlowMarket { venue: Venue::BinanceSpot, symbol: "TEST".into() };
    let (h1, h2) = (depth::header(&m, &cent(), 1000), depth::header(&m, &Decimal { mant: 1, exp: -1, ok: true }, 1000));
    {
        let mut a = Writer::new(dir.clone(), h1);
        a.append(&small_rec(t0));
        a.append(&small_rec(t0 + 1000));
    }
    {
        let mut w = Writer::new(dir.clone(), h2);
        w.append(&small_rec(t0 + 2000));
    }
    assert_eq!(depth::load_range(&dir, t0, t0 + 3600000, Some(&h1)).len(), 2);
    assert_eq!(depth::load_range(&dir, t0, t0 + 3600000, None).len(), 3);
}

#[test]
#[ignore = "bug: data/depth.rs has no lock on a heatmap folder: two Deepwater instances on the same data folder both append to the hour's file (Qt HeatmapWriter refuses the second one: \"another Deepwater\", audit_batch3_tests.cpp:174-185) — charts owner"]
fn audit_d13_one_heatmap_writer_per_folder() {
    let dir = temp_dir("hm-lock").join("spot-TEST");
    let t0 = 1795000000000 - 1795000000000 % 3600000;
    let h = depth::header(&FlowMarket { venue: Venue::BinanceSpot, symbol: "TEST".into() }, &cent(), 1000);
    let mut a = Writer::new(dir.clone(), h);
    a.append(&small_rec(t0));
    a.flush();
    let mut b = Writer::new(dir.clone(), h); // a second Deepwater on the same data folder
    b.append(&small_rec(t0 + 1000));
    b.flush();
    assert_eq!(depth::load_range(&dir, t0, t0 + 3600000, None).len(), 1, "the second writer must be refused");
}

// ------------------------------------------------------------------------------------------------ rendering

#[test]
fn heatmap_colours_empty_and_below_contrast_codes_are_transparent_the_top_code_is_the_palettes_last_colour() {
    let deep = palette("Deep");
    let lut = |c: u16, pal: &[(f64, u32)], linear: bool, opacity: f64| ramp(c, 1000, 3000, linear, 1.0).map(|t| colour_at(pal, t, opacity)).unwrap_or(0);
    assert_eq!(lut(0, &deep, false, 1.0), 0);
    assert_eq!(lut(999, &deep, false, 1.0), 0);
    assert_ne!(lut(1000, &deep, false, 1.0), 0);
    assert_eq!(lut(3000, &deep, false, 1.0), 0xffffffff); // Deep ends white, opaque
    assert_eq!(lut(65534, &deep, false, 1.0), 0xffffffff); // above the contrast: clamped to the top
    assert_eq!(lut(HATCH, &deep, false, 1.0), 0); // the hatching marker is never a colour of the ramp
    // brighter with the quantity: the alpha never goes down along the ramp
    let mut prev = 0;
    for c in (1000..=3000).step_by(10) {
        let a = lut(c as u16, &deep, false, 1.0) >> 24;
        assert!(a >= prev);
        prev = a;
    }
    // linear scale: the middle quantity sits higher on the ramp than the middle code does in log
    let mono = palette("Mono");
    assert!((lut(2000, &mono, true, 1.0) >> 24) < (lut(2000, &mono, false, 1.0) >> 24));
    // opacity 50 %: the top colour (white, opaque) becomes half transparent (the canvas takes straight ARGB here, the
    // Qt table was premultiplied)
    assert_eq!(lut(3000, &deep, false, 0.5) >> 24, 128);
}

#[test]
fn heatmap_contrast_percentiles_of_the_non_zero_codes() {
    let mut h = vec![0u32; 65536];
    for c in 100..200 {
        h[c] = 1; // 100 codes once each
    }
    h[0] = 100000; // empty rows never count
    assert_eq!(contrast_of(&h, 5.0, 99.5), (104, 198)); // ranks floor(99 · 0.05) = 4, floor(99 · 0.995) = 98
    assert_eq!(contrast_of(&vec![0; 65536], 5.0, 99.5).0, 1);
    let mut one = vec![0u32; 65536];
    one[700] = 50;
    assert_eq!(contrast_of(&one, 5.0, 99.5), (700, 700 + 512)); // a single level: one doubling of range above it
}

fn rec_at(base: i64, row_ticks: i32, rows: &[(usize, u16)], flags: u8) -> Record {
    let mut r = Record { time_ms: 0, base_ticks: base, best_bid: 0, best_ask: 0, row_ticks, flags, codes: [0; ROWS] };
    for &(i, c) in rows {
        r.codes[i] = c;
    }
    r
}

#[test]
fn heatmap_pixels_rows_mapped_to_price_rows_the_largest_per_pixel_out_of_band_empty_missing_hatched() {
    // band from tick 1000, 10 ticks a row: row 5 = 1050…1059 (code 500), row 6 = 1060…1069 (code 700)
    let a = rec_at(1000, 10, &[(5, 500), (6, 700)], 0);
    // pixel rows (top, bottom ticks): row 6 | row 5 | rows 5–6 | far above the band
    let top = [1069, 1059, 1069, 900000];
    let bottom = [1060, 1050, 1050, 899990];
    let mut px = [0u16; 4];
    raster_codes(&[&a], &top, &bottom, false, &mut px);
    assert_eq!(px, [700, 500, 700, NO_DATA]); // two price rows in one pixel: the larger; outside the band: nothing
    // two records in one pixel column (zoomed out in time): the larger of both, even from a band anchored elsewhere
    let b = rec_at(1050, 5, &[(0, 900)], 0); // ticks 1050…1054
    raster_codes(&[&a, &b], &top, &bottom, false, &mut px);
    assert_eq!(px[1], 900);
    assert_eq!(px[0], 700);
    // only Missing records: hatched, never "empty"
    let m = rec_at(1000, 10, &[], MISSING);
    raster_codes(&[&m], &top, &bottom, false, &mut px);
    assert_eq!(px[0], HATCH);
    // Missing next to data: the data wins
    raster_codes(&[&m, &a], &top, &bottom, false, &mut px);
    assert_eq!(px[0], 700);
    // no record (before the history, or a stream gap): nothing
    raster_codes(&[], &top, &bottom, false, &mut px);
    assert_eq!(px[0], NO_DATA);
}

#[test]
fn heatmap_codes_sum_of_the_price_rows_in_one_pixel_hatching_marker_repeated_pixels() {
    // rows 5 and 6: 1.0 and 3.0 → sum 4.0; largest 3.0
    let a = rec_at(1000, 10, &[(5, encode_qty(1.0)), (6, encode_qty(3.0))], 0);
    let top = [1069, 1069, 1059];
    let bottom = [1050, 1050, 1050];
    let mut c = [0u16; 3];
    raster_codes(&[&a], &top, &bottom, true, &mut c);
    assert!((decode_qty(c[0]) - 4.0).abs() < 4.0 * 7e-4);
    assert_eq!(c[1], c[0]); // same ticks as the pixel above: same value
    assert!((decode_qty(c[2]) - 1.0).abs() < 7e-4);
    raster_codes(&[&a], &top, &bottom, false, &mut c);
    assert_eq!(c[0], encode_qty(3.0));
    // two records: the sum of each, then the larger of the two sums (sum over price, largest over time)
    let b = rec_at(1000, 10, &[(5, encode_qty(2.5)), (6, encode_qty(2.5))], 0);
    let mut one = [0u16; 1];
    raster_codes(&[&a, &b], &top[..1], &bottom[..1], true, &mut one);
    assert!((decode_qty(one[0]) - 5.0).abs() < 5.0 * 7e-4);
    // only Missing: the hatching marker
    let m = rec_at(1000, 10, &[], MISSING);
    let mut two = [0u16; 2];
    raster_codes(&[&m], &top[..2], &bottom[..2], false, &mut two);
    assert_eq!(two, [HATCH, HATCH]);
}

// ------------------------------------------------------------------------------------------------ futures data

#[test]
fn futures_data_a_liquidation_order_from_the_force_order_stream() {
    let (e, sym) = parse_force_order(br#"{"e":"forceOrder","E":1795030327233,"o":{"s":"BTCUSDT","S":"SELL","o":"LIMIT","f":"IOC","q":"0.367","p":"62520.00","ap":"62766.70","X":"FILLED","l":"0.367","z":"0.367","T":1795030327122,"ps":"BTCUSDT","st":1}}"#).unwrap();
    assert_eq!(sym, "BTCUSDT");
    assert_eq!(e.time_ms, 1795030327122);
    assert_eq!(e.price, 62766.70); // the average fill, not the order's limit
    assert_eq!(e.qty, 0.367);
    assert!(e.long_liquidated); // a SELL closes a long
    let (e, _) = parse_force_order(br#"{"e":"forceOrder","o":{"s":"ETHUSDT","S":"BUY","p":"1800","ap":"0","z":"2","T":5}}"#).unwrap();
    assert!(!e.long_liquidated);
    assert_eq!(e.price, 1800.0); // no average yet: the order price
    assert!(parse_force_order(br#"{"e":"forceOrder","o":{"s":"ETHUSDT","S":"BUY","p":"1800","ap":"0","z":"0","T":5}}"#).is_none()); // nothing filled
    assert!(parse_force_order(br#"{"e":"aggTrade","o":{}}"#).is_none());
    assert!(parse_force_order(b"not json").is_none());
}

#[test]
fn futures_data_points_lined_up_with_bars_last_at_or_before_the_close_not_too_old() {
    let pts = [(300, 1.0), (600, 2.0), (900, 3.0)];
    let bars = [100, 300, 450, 600, 899, 1500, 2000];
    let v = align(&bars, &pts, 600);
    assert!(v[0].is_nan()); // before the first point
    assert_eq!(v[1..6], [1.0, 1.0, 2.0, 2.0, 3.0]); // at a point; 600 ms after the last: still accepted
    assert!(v[6].is_nan()); // 1100 ms after: too old (the series stopped)
    assert_eq!(align(&bars, &[(300, 2.5)], 1000)[2], 2.5);
}

#[test]
fn futures_data_brackets_maintenance_amounts_from_caps_and_rates_unknown_symbols_assumed() {
    let bt = binance_brackets("BTCUSDT");
    assert_eq!(bt.len(), 12);
    assert_eq!(bt[0].mmr, 0.004);
    assert_eq!(bt[0].max_leverage, 125);
    // the amounts Binance publishes follow from the caps and rates: 0, 50, 950, 11 450, 131 450, 481 450, 2 981 450 …
    let want = [0.0, 50.0, 950.0, 11450.0, 131450.0, 481450.0, 2981450.0, 14481450.0, 26481450.0, 41481450.0, 121481450.0, 421481450.0];
    for (b, w) in bt.iter().zip(want) {
        assert!((b.cum - w).abs() < 1e-6, "{} vs {w}", b.cum);
    }
    assert_eq!(binance_brackets("DOGEUSDT").len(), 1);
}
