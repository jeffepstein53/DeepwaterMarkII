// Builds dw-translate with swiftc from swift/dw-translate.swift on macOS targets (see src/lib.rs). Other targets: nothing
// to build (the translator answers that no helper runs there).
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=swift/dw-translate.swift");
    println!("cargo:rerun-if-env-changed=DW_TRANSLATE_SKIP");
    let target = std::env::var("TARGET").unwrap();
    if !target.ends_with("-apple-darwin") {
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
