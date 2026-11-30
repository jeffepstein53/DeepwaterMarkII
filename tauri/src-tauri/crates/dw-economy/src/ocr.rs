//! On-device text recognition of a picture (the Qt app's macro::ocr): Apple Vision on macOS / iOS (src/ocr.m, built by
//! build.rs), Windows.Media.Ocr on Windows (src/ocr_win.rs, the Qt app's platform/WinOcr.cpp), nothing elsewhere.
//! Synchronous and slow (≈ 0.3–1 s): call from `spawn_blocking`.

/// One recognised line; box in image units 0..1, origin top-left.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Line {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
impl Line {
    pub fn new(text: &str, x: f64, y: f64, w: f64, h: f64) -> Line {
        Line { text: text.into(), x, y, w, h }
    }
}

/// Whether this build reads pictures (Apple platforms and Windows).
pub const AVAILABLE: bool = cfg!(any(target_os = "macos", target_os = "ios", windows));

#[cfg(windows)]
#[path = "ocr_win.rs"]
mod win;
#[cfg(windows)]
pub use win::recognize;

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod ffi {
    extern "C" {
        pub fn dw_ocr_recognize(bytes: *const u8, len: usize) -> *mut std::os::raw::c_char;
        pub fn dw_ocr_free(s: *mut std::os::raw::c_char);
    }
}

/// The text lines of a PNG / JPEG picture; empty on failure or on platforms without OCR.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn recognize(image: &[u8]) -> Vec<Line> {
    if image.is_empty() {
        return vec![];
    }
    // SAFETY: the C side reads `len` bytes and returns a malloc'd NUL-terminated string (or NULL), freed below.
    let json = unsafe {
        let p = ffi::dw_ocr_recognize(image.as_ptr(), image.len());
        if p.is_null() {
            return vec![];
        }
        let s = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
        ffi::dw_ocr_free(p);
        s
    };
    let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    v.as_array()
        .into_iter()
        .flatten()
        .map(|o| Line {
            text: o["t"].as_str().unwrap_or("").to_string(),
            x: o["x"].as_f64().unwrap_or(0.0),
            y: o["y"].as_f64().unwrap_or(0.0),
            w: o["w"].as_f64().unwrap_or(0.0),
            h: o["h"].as_f64().unwrap_or(0.0),
        })
        .collect()
}
#[cfg(not(any(target_os = "macos", target_os = "ios", windows)))]
pub fn recognize(_image: &[u8]) -> Vec<Line> {
    vec![]
}
