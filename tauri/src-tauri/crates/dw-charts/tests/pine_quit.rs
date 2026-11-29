//! Port of pine_tests.cpp "at quit the runs under way are stopped and waited for" (audit G7), in a test binary of its
//! own: the quit flag stops every run of the process.
mod common;
use common::*;
use dw_charts::core::pine::{self, Options};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const ENDLESS: &str = "//@version=5\nindicator(\"Endless\")\nvar float s = 0.0\nfor i = 0 to 100000000\n    s += math.sin(i)\nplot(s)\n";

#[test]
fn pine_at_quit_the_runs_under_way_are_stopped_and_waited_for() {
    let bars = btc();
    let o = Options { timeout_ms: 60000, ..Default::default() };
    let runs: Vec<_> = (0..2)
        .map(|_| {
            let (b, o) = (bars.clone(), o.clone());
            std::thread::spawn(move || pine::run(ENDLESS, &b, &o))
        })
        .collect();
    std::thread::sleep(Duration::from_millis(300));
    let clock = Instant::now();
    pine::stop_runs_for_quit();
    for r in runs {
        let r = r.join().unwrap();
        assert!(!r.ok());
    }
    assert!(clock.elapsed() < Duration::from_secs(5));
    pine::QUITTING.store(false, Ordering::Relaxed); // (the Qt resetQuitForTests)
    assert!(pine::run("//@version=5\nindicator(\"After\")\nplot(close)\n", &bars, &Options::default()).ok()); // runs again once reset
}
