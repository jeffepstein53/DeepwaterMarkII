// iOS targets: swift/DWPlatformIOS.swift and swift/DWBackgroundIOS.swift built with swiftc into a static library linked
// into this crate (see src/lib.rs).
// Other targets: nothing to build.
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=swift/DWPlatformIOS.swift");
    println!("cargo:rerun-if-changed=swift/DWBackgroundIOS.swift");
    println!("cargo:rerun-if-env-changed=IPHONEOS_DEPLOYMENT_TARGET");
    let target = std::env::var("TARGET").unwrap();
    if !target.contains("-apple-ios") {
        return;
    }
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let srcs = [manifest.join("swift/DWPlatformIOS.swift"), manifest.join("swift/DWBackgroundIOS.swift")];
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let sim = target.ends_with("-sim") || target.starts_with("x86_64");
    let sdk = if sim { "iphonesimulator" } else { "iphoneos" };
    let arch = if target.starts_with("aarch64") { "arm64" } else { "x86_64" };
    // the Qt app's minimum (iOS 18)
    let min = std::env::var("IPHONEOS_DEPLOYMENT_TARGET").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "18.0".into());
    let triple = format!("{arch}-apple-ios{min}{}", if sim { "-simulator" } else { "" });
    let sdk_path = run("xcrun", &["--sdk", sdk, "--show-sdk-path"]);
    let swiftc = run("xcrun", &["--sdk", sdk, "--find", "swiftc"]);
    let lib = out_dir.join("libdwplatform_ios.a");
    let st = Command::new(&swiftc)
        .args(["-parse-as-library", "-O", "-emit-library", "-static", "-module-name", "DWPlatform", "-target", &triple, "-sdk", &sdk_path])
        .args(&srcs)
        .arg("-o")
        .arg(&lib)
        .status()
        .expect("swiftc (Xcode) is needed to build the iOS platform code");
    assert!(st.success(), "swiftc failed ({st}) building the iOS platform code");
    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=dwplatform_ios");
    // where the autolinked Swift libraries are (the runtime itself is the system's)
    println!("cargo:rustc-link-search=native={sdk_path}/usr/lib/swift");
    if let Some(tc) = PathBuf::from(&swiftc).parent().and_then(|b| b.parent()) {
        println!("cargo:rustc-link-search=native={}", tc.join("lib/swift").join(sdk).display());
    }
    println!("cargo:rustc-link-lib=framework=UIKit");
    println!("cargo:rustc-link-lib=framework=BackgroundTasks");
}

fn run(prog: &str, args: &[&str]) -> String {
    let o = Command::new(prog).args(args).output().unwrap_or_else(|e| panic!("{prog}: {e}"));
    assert!(o.status.success(), "{prog} {args:?} failed");
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}
