//! The platform OCR engine (Apple Vision on macOS / iOS, Windows.Media.Ocr on Windows) on a known picture, from a worker
//! thread as the RBA / RBNZ reader calls it: the Qt app's `--selftest` "ocr" check (app/SelfTest.cpp), which its Windows
//! CI ran. Elsewhere (Linux, Android) there is no engine: the test only checks that nothing is read.
use dw_economy::ocr;

#[test]
fn reads_the_selftest_picture() {
    let png = include_bytes!("ocr-selftest.png").to_vec();
    let lines = std::thread::spawn(move || ocr::recognize(&png)).join().unwrap();
    if !ocr::AVAILABLE {
        assert!(lines.is_empty());
        return;
    }
    let read: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
    println!("read: {}", read.join(" | "));
    assert!(lines.iter().any(|l| l.text.to_uppercase().contains("SELFTEST")), "SELFTEST not read: {read:?}");
    assert!(lines.iter().any(|l| l.text.contains("4.35")), "4.35 not read: {read:?}");
    for l in &lines {
        // boxes in image units, origin top-left
        assert!(l.x >= -0.01 && l.x + l.w <= 1.01 && l.y >= -0.01 && l.y + l.h <= 1.01 && l.h > 0.0, "box out of the picture: {l:?}");
    }
    let top = lines.iter().find(|l| l.text.to_uppercase().contains("SELFTEST")).unwrap();
    let low = lines.iter().find(|l| l.text.contains("4.35")).unwrap();
    assert!(top.y < low.y, "origin not at the top: {top:?} / {low:?}");
}
