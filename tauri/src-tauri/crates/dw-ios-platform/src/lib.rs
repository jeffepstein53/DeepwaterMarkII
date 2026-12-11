//! The iOS system sheets Deepwater uses (swift/DWPlatformIOS.swift, linked by build.rs on iOS targets):
//! - `print(file)`: the system print sheet (the Qt app's banks::pdf::print under TARGET_OS_IPHONE: AirPrint, or Save to
//!   Files as PDF), where a webview's window.print() does nothing;
//! - `preview(file)`: the file in the system viewer (Quick Look, with Share / Open in…), what the Qt app's
//!   QDesktopServices::openUrl does with a local file on iOS.
//!
//! - `background_register(run)`, `background_done(token, ok)`, `background_schedule(on)`: the background refreshes iOS
//!   grants (BGAppRefreshTask, swift/DWBackgroundIOS.swift), the background daemon's work on iOS (crates/dw-daemon).
//!
//! Elsewhere print and preview answer false (desktop systems print and open files their own way) and the background
//! functions do nothing.
use std::path::Path;

#[cfg(target_os = "ios")]
mod ffi {
    use std::ffi::c_char;
    extern "C" {
        pub fn dw_ios_print(path: *const c_char) -> bool;
        pub fn dw_ios_preview(path: *const c_char) -> bool;
        pub fn dw_ios_bg_register(run: extern "C" fn(u64));
        pub fn dw_ios_bg_done(token: u64, ok: bool);
        pub fn dw_ios_bg_schedule(on: bool);
        pub fn dw_ios_on_background(save: extern "C" fn());
    }
}

/// The system print sheet for the file; true when it was asked for.
pub fn print(file: &Path) -> bool {
    #[cfg(target_os = "ios")]
    {
        let Ok(c) = std::ffi::CString::new(file.to_string_lossy().as_bytes()) else { return false };
        // SAFETY: the Swift side copies the string (String(cString:)) before returning
        unsafe { ffi::dw_ios_print(c.as_ptr()) }
    }
    #[cfg(not(target_os = "ios"))]
    {
        let _ = file;
        false
    }
}

/// The file in the system viewer; true when it was asked for.
pub fn preview(file: &Path) -> bool {
    #[cfg(target_os = "ios")]
    {
        let Ok(c) = std::ffi::CString::new(file.to_string_lossy().as_bytes()) else { return false };
        // SAFETY: as in print
        unsafe { ffi::dw_ios_preview(c.as_ptr()) }
    }
    #[cfg(not(target_os = "ios"))]
    {
        let _ = file;
        false
    }
}

/// Registers the background refresh task and the function iOS's runs call with their token (once, before the app
/// finishes launching). The function must answer each token with [`background_done`].
pub fn background_register(run: extern "C" fn(u64)) {
    #[cfg(target_os = "ios")]
    // SAFETY: a plain function pointer, kept by Swift for the process's life
    unsafe {
        ffi::dw_ios_bg_register(run)
    }
    #[cfg(not(target_os = "ios"))]
    let _ = run;
}

/// A background run is over (ok: everything refreshed).
pub fn background_done(token: u64, ok: bool) {
    #[cfg(target_os = "ios")]
    // SAFETY: plain values
    unsafe {
        ffi::dw_ios_bg_done(token, ok)
    }
    #[cfg(not(target_os = "ios"))]
    let _ = (token, ok);
}

/// `save` called (on a background queue, within a background task) each time the app goes to the background.
pub fn on_background(save: extern "C" fn()) {
    #[cfg(target_os = "ios")]
    // SAFETY: a plain function pointer, kept by Swift for the process's life
    unsafe {
        ffi::dw_ios_on_background(save)
    }
    #[cfg(not(target_os = "ios"))]
    let _ = save;
}

/// The next background refresh asked for (on) or cancelled (off).
pub fn background_schedule(on: bool) {
    #[cfg(target_os = "ios")]
    // SAFETY: a plain value
    unsafe {
        ffi::dw_ios_bg_schedule(on)
    }
    #[cfg(not(target_os = "ios"))]
    let _ = on;
}
