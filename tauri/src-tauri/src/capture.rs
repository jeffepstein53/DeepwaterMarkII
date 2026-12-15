//! The window's own pixels, for the screen capture into a note (ui/shell/capture.ts): the command `capture_snapshot`
//! gives a PNG of what the webview shows, at the screen's resolution, from the webview itself (its canvases, WebGL
//! globe and fonts exactly as painted; the page could only redraw its HTML, and not its canvases' GPU layers). The page
//! crops the zones from it and puts them together. Nothing leaves the machine and nothing is written: the PNG goes
//! back to the page only.
//! - macOS: WKWebView `takeSnapshotWithConfiguration:completionHandler:` (after the next screen update), its image
//!   written as PNG by NSBitmapImageRep;
//! - Windows: WebView2 `CapturePreview` (PNG) into a stream in memory;
//! - Linux: WebKitGTK `webkit_web_view_get_snapshot` (the visible region) written as PNG by cairo;
//! - iOS, Android: none (the capture is off on phones).
//!
//! The snapshot is asked on the main thread (`with_webview`); the platform answers later on it, the result comes back
//! through a channel.

type Png = Result<Vec<u8>, String>;

/// A PNG of the webview as it shows now (bytes, no base64).
#[tauri::command]
pub async fn capture_snapshot(webview: tauri::Webview) -> Result<tauri::ipc::Response, String> {
    let (tx, rx) = tokio::sync::oneshot::channel::<Png>();
    take(&webview, tx)?;
    let png = tokio::time::timeout(std::time::Duration::from_secs(15), rx)
        .await
        .map_err(|_| "the screen capture did not answer".to_string())?
        .map_err(|_| "the screen capture stopped".to_string())??;
    Ok(tauri::ipc::Response::new(png))
}

/// The sender, taken by whichever answer comes first (the platform's callback, or an error before it is called).
#[cfg(desktop)]
#[derive(Clone)]
struct Answer(std::sync::Arc<std::sync::Mutex<Option<tokio::sync::oneshot::Sender<Png>>>>);
#[cfg(desktop)]
impl Answer {
    fn new(tx: tokio::sync::oneshot::Sender<Png>) -> Self {
        Self(std::sync::Arc::new(std::sync::Mutex::new(Some(tx))))
    }
    fn send(&self, v: Png) {
        if let Some(tx) = self.0.lock().ok().and_then(|mut g| g.take()) {
            let _ = tx.send(v);
        }
    }
}

#[cfg(target_os = "macos")]
fn take(webview: &tauri::Webview, tx: tokio::sync::oneshot::Sender<Png>) -> Result<(), String> {
    let answer = Answer::new(tx);
    webview
        .with_webview(move |pw| {
            use block2::RcBlock;
            use objc2::MainThreadMarker;
            use objc2_app_kit::NSImage;
            use objc2_foundation::NSError;
            use objc2_web_kit::{WKSnapshotConfiguration, WKWebView};
            let Some(mtm) = MainThreadMarker::new() else {
                answer.send(Err("not on the main thread".into()));
                return;
            };
            // SAFETY: Tauri gives the window's WKWebView, alive while its closure runs on the main thread
            let wv: &WKWebView = unsafe { &*pw.inner().cast::<WKWebView>() };
            let cfg = unsafe { WKSnapshotConfiguration::new(mtm) };
            // what is on screen after the page's last change (the picker's veil gone)
            unsafe { cfg.setAfterScreenUpdates(true) };
            let a = answer.clone();
            let done = RcBlock::new(move |img: *mut NSImage, err: *mut NSError| {
                // SAFETY: WebKit passes an image or an error, valid during the call
                let out = match (unsafe { img.as_ref() }, unsafe { err.as_ref() }) {
                    (Some(img), _) => png_of(img),
                    (None, Some(e)) => Err(e.localizedDescription().to_string()),
                    (None, None) => Err("no image".into()),
                };
                a.send(out);
            });
            unsafe { wv.takeSnapshotWithConfiguration_completionHandler(Some(&cfg), &done) };
        })
        .map_err(|e| e.to_string())
}

/// The snapshot as PNG, at its pixel size (2 pixels a point on a Retina screen), colour profile kept.
#[cfg(target_os = "macos")]
fn png_of(img: &objc2_app_kit::NSImage) -> Png {
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
    use objc2_foundation::NSDictionary;
    let tiff = img.TIFFRepresentation().ok_or("the image has no pixels")?;
    let rep = NSBitmapImageRep::imageRepWithData(&tiff).ok_or("the image has no bitmap")?;
    // SAFETY: an empty dictionary of the right types
    let png = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }.ok_or("PNG encoding failed")?;
    Ok(png.to_vec())
}

#[cfg(windows)]
fn take(webview: &tauri::Webview, tx: tokio::sync::oneshot::Sender<Png>) -> Result<(), String> {
    let answer = Answer::new(tx);
    webview
        .with_webview(move |pw| {
            use webview2_com::CapturePreviewCompletedHandler;
            use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
            use windows::Win32::Foundation::HGLOBAL;
            use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
            let a = answer.clone();
            let started = (|| -> windows::core::Result<()> {
                // SAFETY: COM calls on the window's thread, where WebView2 lives
                unsafe {
                    let core = pw.controller().CoreWebView2()?;
                    let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
                    let read = stream.clone();
                    let handler = CapturePreviewCompletedHandler::create(Box::new(move |r| {
                        a.send(r.and_then(|_| read_all(&read)).map_err(|e| e.message().to_string()));
                        Ok(())
                    }));
                    core.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &handler)
                }
            })();
            if let Err(e) = started {
                answer.send(Err(e.message().to_string()));
            }
        })
        .map_err(|e| e.to_string())
}

/// The stream's bytes, from its start.
#[cfg(windows)]
unsafe fn read_all(s: &windows::Win32::System::Com::IStream) -> windows::core::Result<Vec<u8>> {
    use windows::Win32::System::Com::STREAM_SEEK_SET;
    unsafe {
        s.Seek(0, STREAM_SEEK_SET, None)?;
        let mut out = Vec::new();
        let mut buf = vec![0u8; 1 << 16];
        loop {
            let mut n = 0u32;
            s.Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut n)).ok()?;
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n as usize]);
        }
        Ok(out)
    }
}

#[cfg(target_os = "linux")]
fn take(webview: &tauri::Webview, tx: tokio::sync::oneshot::Sender<Png>) -> Result<(), String> {
    let answer = Answer::new(tx);
    webview
        .with_webview(move |pw| {
            use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt};
            let a = answer.clone();
            pw.inner().snapshot(SnapshotRegion::Visible, SnapshotOptions::NONE, None::<&webkit2gtk::gio::Cancellable>, move |r| {
                a.send(r.map_err(|e| e.to_string()).and_then(|s| {
                    let img = cairo::ImageSurface::try_from(s).map_err(|_| "not an image surface".to_string())?;
                    let mut out = Vec::new();
                    img.write_to_png(&mut out).map_err(|e| e.to_string())?;
                    Ok(out)
                }));
            });
        })
        .map_err(|e| e.to_string())
}

#[cfg(mobile)]
fn take(_webview: &tauri::Webview, _tx: tokio::sync::oneshot::Sender<Png>) -> Result<(), String> {
    Err("no screen capture on this device".into())
}
