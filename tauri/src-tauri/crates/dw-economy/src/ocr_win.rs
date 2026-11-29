//! Windows: on-device text recognition with Windows.Media.Ocr, part of Windows 10 and 11 (the Qt app's
//! src/platform/WinOcr.cpp). Same contract as the Apple Vision version (src/ocr.m): synchronous, called from a worker
//! thread (`spawn_blocking`), lines with their box in image units 0..1, origin top-left (the words' boxes joined).
//!
//! The picture (PNG / JPEG) is decoded by Windows itself (Windows.Graphics.Imaging.BitmapDecoder, where the Qt app used
//! QImage), straight to the Bgra8 premultiplied bitmap the OCR engine reads, scaled down when it is larger than
//! OcrEngine.MaxImageDimension (the boxes are relative anyway). English first (the pictures are English tables), else
//! the user's own languages.
use super::Line;
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

/// The multithreaded apartment, held for the whole life of the program whichever threads come and go: the OCR classes'
/// factories are cached for the process, and an apartment joined by a pool thread alone would go away with that thread
/// (its DLLs unloaded, the next picture calling a factory that is no longer there: the Qt app's 2026-11-25 crash). A
/// thread without an apartment of its own is in this one.
fn keep_apartment() {
    static KEPT: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    KEPT.get_or_init(|| {
        // SAFETY: plain COM call; the cookie is never given back, on purpose.
        if let Err(e) = unsafe { windows::Win32::System::Com::CoIncrementMTAUsage() } {
            log::warn!("[ocr] no multithreaded apartment ({:#010x})", e.code().0);
        }
    });
}

fn engine() -> Option<OcrEngine> {
    let en = Language::CreateLanguage(&HSTRING::from("en-US")).ok();
    if let Some(en) = en {
        if OcrEngine::IsLanguageSupported(&en).unwrap_or(false) {
            if let Ok(e) = OcrEngine::TryCreateFromLanguage(&en) {
                return Some(e);
            }
        }
    }
    OcrEngine::TryCreateFromUserProfileLanguages().ok()
}

fn read(image: &[u8]) -> windows::core::Result<Vec<Line>> {
    let Some(e) = engine() else {
        log::warn!("[ocr] no Windows OCR language installed");
        return Ok(vec![]);
    };
    // the picture's bytes in a stream Windows' decoder reads
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::new()?;
    writer.WriteBytes(image)?;
    let buffer = writer.DetachBuffer()?;
    stream.WriteAsync(&buffer)?.join()?;
    stream.Seek(0)?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
    let (w0, h0) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
    if w0 == 0 || h0 == 0 {
        return Ok(vec![]);
    }
    // Windows OCR refuses pictures beyond MaxImageDimension: scaled down, aspect kept
    let max_side = OcrEngine::MaxImageDimension()?.max(1);
    let transform = BitmapTransform::new()?;
    let (mut w, mut h) = (w0, h0);
    if w0 > max_side || h0 > max_side {
        let k = f64::from(max_side) / f64::from(w0.max(h0));
        w = ((f64::from(w0) * k).round() as u32).clamp(1, max_side);
        h = ((f64::from(h0) * k).round() as u32).clamp(1, max_side);
        transform.SetScaledWidth(w)?;
        transform.SetScaledHeight(h)?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    }
    let bitmap = decoder
        .GetSoftwareBitmapTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied, &transform, ExifOrientationMode::IgnoreExifOrientation, ColorManagementMode::DoNotColorManage)?
        .join()?;
    let result = e.RecognizeAsync(&bitmap)?.join()?;
    let (fw, fh) = (f64::from(w), f64::from(h));
    let mut out = vec![];
    for line in &result.Lines()? {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for word in &line.Words()? {
            let b = word.BoundingRect()?;
            x0 = x0.min(f64::from(b.X));
            y0 = y0.min(f64::from(b.Y));
            x1 = x1.max(f64::from(b.X + b.Width));
            y1 = y1.max(f64::from(b.Y + b.Height));
        }
        if x1 < x0 {
            continue;
        }
        out.push(Line { text: line.Text()?.to_string_lossy(), x: x0 / fw, y: y0 / fh, w: (x1 - x0) / fw, h: (y1 - y0) / fh });
    }
    Ok(out)
}

/// The text lines of a PNG / JPEG picture; empty on failure.
pub fn recognize(image: &[u8]) -> Vec<Line> {
    if image.is_empty() {
        return vec![];
    }
    keep_apartment();
    match read(image) {
        Ok(lines) => lines,
        Err(e) => {
            log::warn!("[ocr] Windows OCR failed: {}", e.message());
            vec![]
        }
    }
}
