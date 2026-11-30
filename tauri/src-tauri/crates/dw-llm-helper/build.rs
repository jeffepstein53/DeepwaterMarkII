// Builds deepwater-llm with CMake from tauri/helpers/llm/main.cpp and tauri/third_party/llama.cpp (see src/lib.rs).
use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    // crates/dw-llm-helper → src-tauri → tauri (helpers/ and third_party/ are there)
    let root = real(manifest.join("../../.."));
    let src_tauri = real(manifest.join("../.."));
    for p in ["helpers/llm/main.cpp", "third_party/llama.cpp/CMakeLists.txt"] {
        println!("cargo:rerun-if-changed={}", root.join(p).display());
    }
    println!("cargo:rerun-if-changed=cpp/CMakeLists.txt");
    println!("cargo:rerun-if-env-changed=DW_LLM_SKIP");
    if std::env::var("DW_LLM_SKIP").map(|v| v == "1").unwrap_or(false) {
        println!("cargo:warning=DW_LLM_SKIP=1: deepwater-llm not built");
        return;
    }
    let target = std::env::var("TARGET").unwrap();
    // iOS and Android: an app cannot start another program there, so no runner (the Qt app's CMakeLists.txt
    // `if(NOT IOS)` around llama.cpp). Also when this crate is the app's build-dependency (compiled for the Mac that
    // builds) during a mobile build: the Tauri CLI names the real target in TAURI_ENV_PLATFORM / TAURI_ENV_TARGET_TRIPLE,
    // and Xcode's build phase (tauri ios xcode-script) runs cargo with the iOS SDK in SDKROOT / PLATFORM_NAME.
    for v in ["TAURI_ENV_PLATFORM", "TAURI_ENV_TARGET_TRIPLE", "SDKROOT", "PLATFORM_NAME"] {
        println!("cargo:rerun-if-env-changed={v}");
    }
    if mobile(&target) || mobile_build() {
        return;
    }
    let exe = if target.contains("windows") { "deepwater-llm.exe" } else { "deepwater-llm" };
    let mut cfg = cmake::Config::new("cpp");
    cfg.define("DW_ROOT", root.to_string_lossy().replace('\\', "/")).profile("Release").build_target("deepwater-llm");
    if which("ninja") {
        cfg.generator("Ninja");
    }
    if target.contains("apple-darwin") {
        cfg.define("CMAKE_OSX_DEPLOYMENT_TARGET", "11.0");
    }
    if target.contains("msvc") {
        // the C/C++ runtime linked in (/MT): no msvcp140.dll / vcruntime140.dll needed beside it (cpp/CMakeLists.txt)
        cfg.static_crt(true);
    }
    let out = cfg.build();
    // build_target skips the install step: the binary is in the build folder
    let built = [out.join("build").join(exe), out.join("build/Release").join(exe), out.join("bin").join(exe)]
        .into_iter()
        .find(|p| p.is_file())
        .expect("deepwater-llm not found after the CMake build");
    // next to the executables of this build: OUT_DIR = target/<profile>/build/<pkg>-<hash>/out
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let profile_dir = out_dir.ancestors().nth(3).map(Path::to_path_buf).unwrap();
    copy(&built, &profile_dir.join(exe));
    // the Tauri sidecar (bundle.externalBin "binaries/deepwater-llm")
    let ext = if target.contains("windows") { ".exe" } else { "" };
    copy(&built, &src_tauri.join("binaries").join(format!("deepwater-llm-{target}{ext}")));
}

/// A build for iOS or Android, whatever this crate is compiled for.
fn mobile_build() -> bool {
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    matches!(env("TAURI_ENV_PLATFORM").as_str(), "ios" | "android")
        || mobile(&env("TAURI_ENV_TARGET_TRIPLE"))
        || env("SDKROOT").contains("/iPhone")
        || env("PLATFORM_NAME").starts_with("iphone")
}

/// iOS (device or simulator) and Android targets.
fn mobile(target: &str) -> bool {
    target.contains("-apple-ios") || target.contains("android")
}

fn copy(from: &Path, to: &Path) {
    if let Some(p) = to.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let tmp = to.with_extension("tmp-copy");
    std::fs::copy(from, &tmp).expect("copy deepwater-llm");
    std::fs::rename(&tmp, to).expect("place deepwater-llm");
}

fn which(prog: &str) -> bool {
    std::env::var_os("PATH").map(|p| std::env::split_paths(&p).any(|d| d.join(prog).is_file())).unwrap_or(false)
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
