//! Port of tests/charts/data/store_tests.cpp (lib/store.js): the data folder, write / read with fallbacks, numbers as
//! JS prints them, the /api/state shallow merge, an unparsable state.json kept aside. (The byte-for-byte
//! JSON.stringify case is in data_layer.rs.) The tests share one folder: they run one at a time.
use dw_charts::data::store::{self, ReadState};
use parking_lot::Mutex;
use serde_json::{json, Value};

fn one_at_a_time() -> parking_lot::MutexGuard<'static, ()> {
    static L: Mutex<()> = Mutex::new(());
    L.lock()
}

#[test]
fn store_the_data_folder_is_inside_the_test_profile_never_the_users() {
    let profile = dw_core::paths::profile_dir().expect("a test profile");
    let d = store::data_dir();
    assert!(d.starts_with(&profile), "{}", d.display());
    assert!(d.ends_with("data/charts"));
}

#[test]
fn store_write_then_read_gives_the_same_value_back_a_missing_or_broken_file_gives_the_fallback() {
    let _l = one_at_a_time();
    let v = json!({"watchlists": {"Main": ["BINANCE:BTCUSDT", "US:AAPL"]}, "theme": "dark", "n": 1.5});
    store::write("roundtrip", &v).unwrap();
    assert_eq!(store::read("roundtrip", Value::Null).0, v);
    assert_eq!(store::read("missing", json!([1])).0, json!([1]));
    std::fs::write(store::data_dir().join("broken.json"), b"{\"a\": ").unwrap();
    assert_eq!(store::read("broken", json!("fb")).0, json!("fb"));
    // JSON.parse takes any value at the top level
    store::write("scalar", &json!(42)).unwrap();
    assert_eq!(store::read("scalar", Value::Null).0, json!(42));
    store::write("str", &json!("x")).unwrap();
    assert_eq!(store::read("str", Value::Null).0, json!("x"));
    std::fs::write(store::data_dir().join("two.json"), b"1, 2").unwrap();
    assert_eq!(store::read("two", json!("fb")).0, json!("fb"));
    // no temporary file left behind
    let tmp: Vec<String> = std::fs::read_dir(store::data_dir()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains("tmp")).collect();
    assert!(tmp.is_empty(), "{tmp:?}");
}

#[test]
fn store_numbers_as_js_prints_them() {
    assert_eq!(store::stringify(&json!([1, "a", {"k": 2}]), 0), "[1,\"a\",{\"k\":2}]");
    assert_eq!(store::number_to_string(100.0), "100");
    assert_eq!(store::number_to_string(1e20), "100000000000000000000");
    assert_eq!(store::number_to_string(1e-6), "0.000001");
    assert_eq!(store::number_to_string(-1234.5678), "-1234.5678");
    assert_eq!(store::number_to_string(5e-324), "5e-324");
}

#[test]
fn store_api_state_put_is_a_shallow_merge() {
    let _l = one_at_a_time();
    store::write("state", &json!({"a": 1, "layout": {"x": 1, "y": 2}})).unwrap();
    let (next, err) = store::merge_state(json!({"layout": {"x": 5}, "b": "two"}).as_object().unwrap());
    assert!(err.is_none());
    let want = json!({"a": 1, "b": "two", "layout": {"x": 5}}); // layout replaced, not merged
    assert_eq!(Value::Object(next), want);
    assert_eq!(store::read("state", Value::Null).0, want);
    let _ = std::fs::remove_file(store::data_dir().join("state.json"));
    assert_eq!(Value::Object(store::merge_state(json!({"z": 0}).as_object().unwrap()).0), json!({"z": 0}));
}

// Audit D22: a state.json that can't be parsed is never merged into (it was taken as {} and overwritten).
#[test]
fn store_an_unparsable_state_json_is_copied_aside_not_merged_into_the_next_save_starts_afresh() {
    let _l = one_at_a_time();
    let dir = store::data_dir();
    let bad_files = || -> Vec<std::path::PathBuf> {
        std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("state.json.bad-")).collect()
    };
    for f in bad_files() {
        let _ = std::fs::remove_file(f);
    }
    let file = dir.join("state.json");
    let broken = b"{\"watchlists\": {\"Main\": [\"US:AAPL\"]}, oops".to_vec(); // a hand edit with a typo
    std::fs::write(&file, &broken).unwrap();
    let (_, err) = store::merge_state(json!({"theme": "light"}).as_object().unwrap());
    assert!(err.is_some());
    let bad = bad_files();
    assert_eq!(bad.len(), 1);
    assert_eq!(std::fs::read(&bad[0]).unwrap(), broken); // the user's text is kept byte for byte
    assert!(!file.exists()); // and nothing was written over it
    let (next, err) = store::merge_state(json!({"theme": "light"}).as_object().unwrap());
    assert!(err.is_none());
    assert_eq!(next["theme"], "light");
    assert_eq!(store::read("state", Value::Null).0["theme"], "light");
    for f in bad {
        let _ = std::fs::remove_file(f);
    }
    let _ = std::fs::remove_file(file);
}

#[test]
fn store_read_tells_a_missing_file_from_an_unparsable_one() {
    let _l = one_at_a_time();
    assert_eq!(store::read("never-written", Value::Null).1, ReadState::Missing);
    std::fs::write(store::data_dir().join("half.json"), b"[1, 2").unwrap();
    assert_eq!(store::read("half", Value::Null).1, ReadState::Unparsable);
    store::write("half", &json!([1, 2])).unwrap();
    assert_eq!(store::read("half", Value::Null).1, ReadState::Ok);
    let _ = std::fs::remove_file(store::data_dir().join("half.json"));
}
