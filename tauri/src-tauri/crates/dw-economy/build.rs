// macOS / iOS: the picture OCR (src/ocr.m, Apple Vision) as the Qt app's src/macro/Ocr.mm. Windows reads pictures with
// Windows.Media.Ocr through the windows crate (src/ocr_win.rs: nothing to build here). Other platforms build without it
// (ocr::recognize returns nothing, a picture is rejected as "not a table", the Qt app's NonApple.cpp behaviour).
fn main() {
    println!("cargo:rerun-if-changed=src/ocr.m");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os == "macos" || os == "ios" {
        cc::Build::new().file("src/ocr.m").flag("-fobjc-arc").flag("-fmodules").compile("dw_ocr");
        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-lib=framework=Vision");
    }
}
