//! The iOS system sheets Deepwater uses (swift/DWPlatformIOS.swift, linked by build.rs on iOS targets):
//! - `print(file)`: the system print sheet (the Qt app's banks::pdf::print under TARGET_OS_IPHONE: AirPrint, or Save to
//!   Files as PDF), where a webview's window.print() does nothing;
//! - `preview(file)`: the file in the system viewer (Quick Look, with Share / Open in…), what the Qt app's
//!   QDesktopServices::openUrl does with a local file on iOS.
//!
//! Elsewhere both answer false (desktop systems print and open files their own way).
use std::path::Path;

#[cfg(target_os = "ios")]
mod ffi {
    use std::ffi::c_char;
    extern "C" {
        pub fn dw_ios_print(path: *const c_char) -> bool;
        pub fn dw_ios_preview(path: *const c_char) -> bool;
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
