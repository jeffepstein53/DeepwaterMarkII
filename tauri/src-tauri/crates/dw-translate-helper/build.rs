// Builds dw-translate with swiftc from swift/dw-translate.swift on macOS targets (see src/lib.rs); on iOS the in-app
// translator (swift/DWTranslateIOS.swift, a static library). Other targets: nothing to build (the translator answers
// that no helper runs there).
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=swift/dw-translate.swift");
    println!("cargo:rerun-if-changed=swift/DWTranslateIOS.swift");
    println!("cargo:rerun-if-env-changed=DW_TRANSLATE_SKIP");
    for v in ["TAURI_ENV_PLATFORM", "SDKROOT", "PLATFORM_NAME"] {
        println!("cargo:rerun-if-env-changed={v}");
    }
    println!("cargo:rerun-if-env-changed=IPHONEOS_DEPLOYMENT_TARGET");
    let target = std::env::var("TARGET").unwrap();
    if target.contains("-apple-ios") {
        ios(&target);
        return;
    }
    if !target.ends_with("-apple-darwin") {
        return;
    }
    // the app's build-dependency (compiled for the Mac that builds) during an iOS or Android build: no sidecar there
    // (the Tauri CLI's TAURI_ENV_PLATFORM; Xcode's build phase runs cargo with the iOS SDK in SDKROOT / PLATFORM_NAME)
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    if matches!(env("TAURI_ENV_PLATFORM").as_str(), "ios" | "android") || env("SDKROOT").contains("/iPhone") || env("PLATFORM_NAME").starts_with("iphone") {
        return;
    }
    if std::env::var("DW_TRANSLATE_SKIP").map(|v| v == "1").unwrap_or(false) {
        println!("cargo:warning=DW_TRANSLATE_SKIP=1: dw-translate not built");
        return;
    }
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let src_tauri = real(manifest.join("../.."));
    let src = manifest.join("swift/dw-translate.swift");
    let arch = if target.starts_with("aarch64") { "arm64" } else { "x86_64" };
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let built = out_dir.join("dw-translate");
    // the oldest macOS that has the Translation framework; the helper itself checks for macOS 26 (see the Swift file)
    // through xcrun with the macOS SDK (the toolchain's swiftc alone does not find the standard library)
    let st = Command::new("xcrun")
        .args(["--sdk", "macosx", "swiftc", "-parse-as-library", "-O", "-target", &format!("{arch}-apple-macos15.0")])
        .arg(&src)
        .arg("-o")
        .arg(&built)
        .status();
    match st {
        Ok(s) if s.success() => {}
        Ok(s) => panic!("swiftc failed ({s}) building dw-translate"),
        Err(e) => {
            println!("cargo:warning=xcrun/swiftc not found ({e}): dw-translate not built, headlines stay in English");
            return;
        }
    }
    // next to the executables of this build: OUT_DIR = target/<profile>/build/<pkg>-<hash>/out
    let profile_dir = out_dir.ancestors().nth(3).map(Path::to_path_buf).unwrap();
    copy(&built, &profile_dir.join("dw-translate"));
    // the Tauri sidecar (tauri.macos.conf.json bundle.externalBin "binaries/dw-translate")
    copy(&built, &src_tauri.join("binaries").join(format!("dw-translate-{target}")));
}

/// iOS: no helper process (an iOS app cannot start one), so the same translator runs in the app, as the Qt app does
/// (CMakeLists.txt `if(IOS)`): swift/DWTranslateIOS.swift built with swiftc into a static library linked into this
/// crate (`dw_translate_start` / `dw_translate_request`, see src/lib.rs). Its objects name the Swift libraries and the
/// Translation framework they need (autolinking); the Xcode project's link finds them.
fn ios(target: &str) {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let src = manifest.join("swift/DWTranslateIOS.swift");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let sim = target.ends_with("-sim") || target.starts_with("x86_64");
    let sdk = if sim { "iphonesimulator" } else { "iphoneos" };
    let arch = if target.starts_with("aarch64") { "arm64" } else { "x86_64" };
    // the Qt app's minimum (iOS 18); TranslationSession(installedSource:target:) itself is checked for iOS 26 at run time
    let min = std::env::var("IPHONEOS_DEPLOYMENT_TARGET").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "18.0".into());
    let triple = format!("{arch}-apple-ios{min}{}", if sim { "-simulator" } else { "" });
    let sdk_path = run("xcrun", &["--sdk", sdk, "--show-sdk-path"]);
    let swiftc = run("xcrun", &["--sdk", sdk, "--find", "swiftc"]);
    let lib = out_dir.join("libdwtranslate_ios.a");
    let st = Command::new(&swiftc)
        .args(["-parse-as-library", "-O", "-emit-library", "-static", "-module-name", "DWTranslate", "-target", &triple, "-sdk", &sdk_path])
        .arg(&src)
        .arg("-o")
        .arg(&lib)
        .status()
        .expect("swiftc (Xcode) is needed to build the iOS translator");
    assert!(st.success(), "swiftc failed ({st}) building DWTranslateIOS.swift");
    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=dwtranslate_ios");
    // where the autolinked Swift libraries are (the runtime itself is the system's)
    println!("cargo:rustc-link-search=native={sdk_path}/usr/lib/swift");
    if let Some(tc) = PathBuf::from(&swiftc).parent().and_then(|b| b.parent()) {
        println!("cargo:rustc-link-search=native={}", tc.join("lib/swift").join(sdk).display());
    }
    println!("cargo:rustc-link-lib=framework=Translation");
}

fn run(prog: &str, args: &[&str]) -> String {
    let o = Command::new(prog).args(args).output().unwrap_or_else(|e| panic!("{prog}: {e}"));
    assert!(o.status.success(), "{prog} {args:?} failed");
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn copy(from: &Path, to: &Path) {
    if let Some(p) = to.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    // unique per build script run: the crate can build twice at once (build-dependency and normal dependency)
    let tmp = to.with_file_name(format!(".{}.{}.tmp", to.file_name().unwrap().to_string_lossy(), std::process::id()));
    std::fs::copy(from, &tmp).expect("copy dw-translate");
    std::fs::rename(&tmp, to).expect("place dw-translate");
}

/// canonicalize without Windows' verbatim prefix (\\?\D:\…): MSVC and CMake cannot open such paths
fn real(p: std::path::PathBuf) -> std::path::PathBuf {
    let c = p.canonicalize().unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let s = c.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return std::path::PathBuf::from(format!(r"\\{rest}"));
    }
    match s.strip_prefix(r"\\?\") {
        Some(rest) => std::path::PathBuf::from(rest),
        None => c,
    }
}
