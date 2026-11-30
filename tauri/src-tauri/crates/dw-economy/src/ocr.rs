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
    v.as_array().into_iter().flatten().map(line_of).collect()
}
#[cfg(not(any(target_os = "macos", target_os = "ios", windows)))]
pub fn recognize(_image: &[u8]) -> Vec<Line> {
    vec![]
}

/// How long a picture's reading is kept: pictures are read for 7 days after they are posted.
const KEPT_SEC: u64 = 8 * 24 * 3600;

/// [`recognize`], kept on disk by the picture's bytes (`<cache>/ocr/<sha256>.json`, 8 days): the same picture is not
/// read again (the next launch, a retry): loading the recognition models costs seconds of CPU and ~100 MB. An empty
/// reading (a failure) is not kept.
pub fn recognize_kept(image: &[u8]) -> Vec<Line> {
    use sha2::{Digest, Sha256};
    if !AVAILABLE || image.is_empty() {
        return recognize(image);
    }
    let dir = dw_core::paths::cache("ocr");
    let file = dir.join(format!("{}.json", hex::encode(Sha256::digest(image))));
    let read = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Vec<serde_json::Value>>(&b).ok());
    if let Some(v) = read {
        return v.iter().map(line_of).collect();
    }
    let lines = recognize(image);
    if !lines.is_empty() {
        let v: Vec<serde_json::Value> = lines.iter().map(|l| serde_json::json!({"t": l.text, "x": l.x, "y": l.y, "w": l.w, "h": l.h})).collect();
        let _ = dw_core::paths::write_atomic(&file, &serde_json::to_vec(&v).unwrap_or_default());
        let now = std::time::SystemTime::now();
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|m| now.duration_since(m).ok()).map(|d| d.as_secs() > KEPT_SEC);
            if old == Some(true) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    lines
}

fn line_of(o: &serde_json::Value) -> Line {
    Line {
        text: o["t"].as_str().unwrap_or("").to_string(),
        x: o["x"].as_f64().unwrap_or(0.0),
        y: o["y"].as_f64().unwrap_or(0.0),
        w: o["w"].as_f64().unwrap_or(0.0),
        h: o["h"].as_f64().unwrap_or(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // A picture read before is answered from its kept reading (exactly the same lines), without reading it again.
    #[test]
    fn kept_reading() {
        use sha2::{Digest, Sha256};
        if !AVAILABLE {
            return;
        }
        let image = b"not really a picture, only its bytes";
        let lines = vec![Line::new("RBA Rate Probabilities", 0.1, 0.05, 0.7123456789012345, 0.04), Line::new("Dec 25 -12.5% 3.60", 1.0 / 3.0, 0.2, 0.5, 1e-9)];
        let v: Vec<serde_json::Value> = lines.iter().map(|l| serde_json::json!({"t": l.text, "x": l.x, "y": l.y, "w": l.w, "h": l.h})).collect();
        let file = dw_core::paths::cache("ocr").join(format!("{}.json", hex::encode(Sha256::digest(image))));
        dw_core::paths::write_atomic(&file, &serde_json::to_vec(&v).unwrap()).unwrap();
        assert_eq!(recognize_kept(image), lines);
        let _ = std::fs::remove_file(file);
    }
}
