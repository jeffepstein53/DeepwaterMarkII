//! A note exported as PDF (ui/pages/notes/notes/export.ts `exportPdf`): the command `print_pdf` prints the window to a
//! PDF file, paginated, with no dialog. The page has put the note's print layer in place (its print CSS shows only the
//! note), and takes it away once this answers. The file is the one a save dialog named: `lib.rs picked_file` makes it
//! there first and refuses any other place, as `write_picked` does.
//! - macOS: the WKWebView's `printOperationWithPrintInfo:` with a job that saves (NSPrintSaveJob) to the file, no print
//!   or progress panel, run for the window (WebKit lays the pages out then; `runOperation` gives blank pages). The
//!   paper is the system's default (the user's printer settings: A4 in most countries, Letter in the US).
//! - Windows: WebView2 `PrintToPdf` (ICoreWebView2_7) with print settings: the paper of the user's region (A4, or
//!   Letter where Windows says so), no header nor footer.
//! - Linux: WebKitGTK `webkit_print_operation_print` to GTK's "Print to File" printer, PDF format, the locale's paper.
//! - iOS, Android: none (the export is off on phones).
//!
//! Margins 15 mm everywhere. The job runs on the main thread (`with_webview`); its end comes back through a channel.

type Done = Result<(), String>;
/// The page's margins, in millimetres.
#[cfg(desktop)]
const MARGIN_MM: f64 = 15.0;

/// The note shown in the window's print layer written as a PDF to `target` (a path a save dialog gave).
#[tauri::command]
pub async fn print_pdf(app: tauri::AppHandle, webview: tauri::Webview, target: String) -> Result<(), String> {
    // a debug build's test (DW_TEST_PDF_TO, set by whoever started the app): that one file taken as picked
    #[cfg(debug_assertions)]
    if std::env::var("DW_TEST_PDF_TO").is_ok_and(|t| t == target) {
        use tauri_plugin_fs::FsExt;
        let _ = app.fs_scope().allow_file(&target);
    }
    // the page writes only where a dialog picked: the file is made there (and nowhere else) before the job runs
    drop(crate::picked_file(&app, &target, true)?);
    let path = std::path::PathBuf::from(&target);
    let (tx, rx) = tokio::sync::oneshot::channel::<Done>();
    print(&webview, &path, tx)?;
    tokio::time::timeout(std::time::Duration::from_secs(120), rx)
        .await
        .map_err(|_| "the PDF was not written in time".to_string())?
        .map_err(|_| "the PDF job stopped".to_string())??;
    // the job may say it is done before the file is whole on some systems: a PDF is there, or an error
    let head = std::fs::read(&path).map(|b| b.starts_with(b"%PDF-")).unwrap_or(false);
    if !head {
        return Err(format!("{target}: no PDF was written"));
    }
    Ok(())
}

/// The sender, taken by whichever answer comes first (the job's end, its failure, or an error before it starts).
#[cfg(desktop)]
#[derive(Clone)]
pub(crate) struct Answer(std::sync::Arc<std::sync::Mutex<Option<tokio::sync::oneshot::Sender<Done>>>>);
#[cfg(desktop)]
impl Answer {
    fn new(tx: tokio::sync::oneshot::Sender<Done>) -> Self {
        Self(std::sync::Arc::new(std::sync::Mutex::new(Some(tx))))
    }
    fn send(&self, v: Done) {
        if let Some(tx) = self.0.lock().ok().and_then(|mut g| g.take()) {
            let _ = tx.send(v);
        }
    }
}

// ---- macOS ----

#[cfg(target_os = "macos")]
mod mac {
    use super::Answer;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool, NSObject};
    use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
    use std::ffi::c_void;

    define_class!(
        /// The print job's delegate: its end (`printOperationDidRun:success:contextInfo:`) answers the command.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "DeepwaterPdfDone"]
        #[ivars = Answer]
        pub(super) struct PdfDone;

        impl PdfDone {
            #[unsafe(method(printOperationDidRun:success:contextInfo:))]
            fn did_run(&self, _op: *mut AnyObject, success: Bool, _ctx: *mut c_void) {
                self.ivars().send(if success.as_bool() { Ok(()) } else { Err("macOS could not write the PDF".into()) });
            }
        }
    );
    impl PdfDone {
        pub(super) fn new(mtm: MainThreadMarker, a: Answer) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(a);
            // SAFETY: NSObject's init
            unsafe { msg_send![super(this), init] }
        }
    }
    thread_local! {
        /// The last job's delegate, kept alive while it runs (the print operation does not retain it).
        pub(super) static KEEP: std::cell::RefCell<Option<Retained<PdfDone>>> = const { std::cell::RefCell::new(None) };
    }
}

#[cfg(target_os = "macos")]
fn print(webview: &tauri::Webview, path: &std::path::Path, tx: tokio::sync::oneshot::Sender<Done>) -> Result<(), String> {
    let answer = Answer::new(tx);
    let path = path.to_str().ok_or("the file's name is not UTF-8")?.to_string();
    webview
        .with_webview(move |pw| {
            use objc2::rc::Retained;
            use objc2::{msg_send, sel, MainThreadMarker};
            use objc2_app_kit::{NSPrintInfo, NSPrintJobSavingURL, NSPrintSaveJob, NSPrintingPaginationMode};
            use objc2_foundation::{NSString, NSURL};
            use objc2_web_kit::WKWebView;
            let Some(mtm) = MainThreadMarker::new() else {
                answer.send(Err("not on the main thread".into()));
                return;
            };
            // SAFETY: Tauri gives the window's WKWebView, alive while its closure runs on the main thread
            let wv: &WKWebView = unsafe { &*pw.inner().cast::<WKWebView>() };
            let Some(window) = wv.window() else {
                answer.send(Err("the note has no window".into()));
                return;
            };
            // the system's settings (its default paper), saved to the file instead of printed
            // SAFETY: NSPrintInfo conforms to NSCopying; `copy` gives a new, owned NSPrintInfo
            let info: Retained<NSPrintInfo> = unsafe { msg_send![&*NSPrintInfo::sharedPrintInfo(), copy] };
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path));
            // SAFETY: the job's keys and values of the types AppKit documents
            unsafe {
                info.setJobDisposition(NSPrintSaveJob);
                info.dictionary().insert(NSPrintJobSavingURL, &*url);
            }
            let m = MARGIN_MM * 72.0 / 25.4;
            info.setLeftMargin(m);
            info.setRightMargin(m);
            info.setTopMargin(m);
            info.setBottomMargin(m);
            info.setHorizontalPagination(NSPrintingPaginationMode::Fit);
            info.setVerticalPagination(NSPrintingPaginationMode::Automatic);
            info.setHorizontallyCentered(false);
            info.setVerticallyCentered(false);
            // SAFETY: on the main thread, with the window's web view
            let op = unsafe { wv.printOperationWithPrintInfo(&info) };
            op.setShowsPrintPanel(false);
            op.setShowsProgressPanel(false);
            // WebKit's print view starts with no size: given the web view's, or the pages come out blank
            if let Some(v) = op.view() {
                v.setFrame(wv.bounds());
            }
            let delegate = mac::PdfDone::new(mtm, answer.clone());
            // SAFETY: the delegate answers the selector with the documented arguments; no context
            unsafe {
                op.runOperationModalForWindow_delegate_didRunSelector_contextInfo(&window, Some(&delegate), Some(sel!(printOperationDidRun:success:contextInfo:)), std::ptr::null_mut());
            }
            mac::KEEP.with(|k| *k.borrow_mut() = Some(delegate));
        })
        .map_err(|e| e.to_string())
}

// ---- Windows ----

/// The paper of the user's region: Letter where Windows says so (the US, Canada …), A4 elsewhere; in inches.
#[cfg(windows)]
fn paper_inches() -> (f64, f64) {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IPAPERSIZE};
    let mut buf = [0u16; 8];
    // SAFETY: the user's default locale (no name), into a buffer of its length
    let n = unsafe { GetLocaleInfoEx(windows::core::PCWSTR::null(), LOCALE_IPAPERSIZE, Some(&mut buf)) };
    let code = String::from_utf16_lossy(&buf[..(n.max(1) as usize - 1).min(buf.len())]);
    // 1 Letter, 5 Legal (Letter's width); 9 A4, 8 A3 … (A4)
    if code == "1" || code == "5" {
        (8.5, 11.0)
    } else {
        (8.27, 11.69)
    }
}

#[cfg(windows)]
fn print(webview: &tauri::Webview, path: &std::path::Path, tx: tokio::sync::oneshot::Sender<Done>) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    let answer = Answer::new(tx);
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    webview
        .with_webview(move |pw| {
            use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2Environment6, ICoreWebView2_7, COREWEBVIEW2_PRINT_ORIENTATION_PORTRAIT};
            use webview2_com::PrintToPdfCompletedHandler;
            use windows::core::Interface;
            let a = answer.clone();
            let started = (|| -> windows::core::Result<()> {
                // SAFETY: COM calls on the window's thread, where WebView2 lives; `wide` ends with a 0 and outlives the call
                unsafe {
                    let core: ICoreWebView2_7 = pw.controller().CoreWebView2()?.cast()?;
                    let env: ICoreWebView2Environment6 = pw.environment().cast()?;
                    let s = env.CreatePrintSettings()?;
                    let (w, h) = paper_inches();
                    let m = MARGIN_MM / 25.4;
                    s.SetOrientation(COREWEBVIEW2_PRINT_ORIENTATION_PORTRAIT)?;
                    s.SetPageWidth(w)?;
                    s.SetPageHeight(h)?;
                    s.SetMarginTop(m)?;
                    s.SetMarginBottom(m)?;
                    s.SetMarginLeft(m)?;
                    s.SetMarginRight(m)?;
                    s.SetShouldPrintBackgrounds(true)?;
                    s.SetShouldPrintHeaderAndFooter(false)?;
                    let handler = PrintToPdfCompletedHandler::create(Box::new(move |r, ok| {
                        a.send(r.map_err(|e| e.message().to_string()).and_then(|_| if ok { Ok(()) } else { Err("WebView2 could not write the PDF".into()) }));
                        Ok(())
                    }));
                    core.PrintToPdf(windows::core::PCWSTR(wide.as_ptr()), &s, &handler)
                }
            })();
            if let Err(e) = started {
                answer.send(Err(e.message().to_string()));
            }
        })
        .map_err(|e| e.to_string())
}

// ---- Linux ----

#[cfg(target_os = "linux")]
thread_local! {
    /// The running job, kept alive until it ends.
    static JOB: std::cell::RefCell<Option<webkit2gtk::PrintOperation>> = const { std::cell::RefCell::new(None) };
}

#[cfg(target_os = "linux")]
fn print(webview: &tauri::Webview, path: &std::path::Path, tx: tokio::sync::oneshot::Sender<Done>) -> Result<(), String> {
    let answer = Answer::new(tx);
    let uri = webkit2gtk::glib::filename_to_uri(path, None).map_err(|e| e.to_string())?.to_string();
    webview
        .with_webview(move |pw| {
            use webkit2gtk::{PrintOperation, PrintOperationExt};
            let op = PrintOperation::new(&pw.inner());
            let s = gtk::PrintSettings::new();
            // GTK's file printer, by its name in the user's language (the name its backend gives it)
            s.set_printer(&webkit2gtk::glib::dgettext(Some("gtk30"), "Print to File"));
            s.set("output-uri", Some(&uri));
            s.set("output-file-format", Some("pdf"));
            let page = gtk::PageSetup::new();
            page.set_paper_size(&gtk::PaperSize::new(None)); // the locale's paper
            page.set_top_margin(MARGIN_MM, gtk::Unit::Mm);
            page.set_bottom_margin(MARGIN_MM, gtk::Unit::Mm);
            page.set_left_margin(MARGIN_MM, gtk::Unit::Mm);
            page.set_right_margin(MARGIN_MM, gtk::Unit::Mm);
            op.set_print_settings(&s);
            op.set_page_setup(&page);
            let a = answer.clone();
            op.connect_failed(move |_, e| a.send(Err(e.to_string())));
            let a = answer.clone();
            op.connect_finished(move |_| {
                a.send(Ok(()));
                JOB.with(|j| j.borrow_mut().take());
            });
            op.print();
            JOB.with(|j| *j.borrow_mut() = Some(op));
        })
        .map_err(|e| e.to_string())
}

#[cfg(mobile)]
fn print(_webview: &tauri::Webview, _path: &std::path::Path, _tx: tokio::sync::oneshot::Sender<Done>) -> Result<(), String> {
    Err("no PDF export on this device".into())
}
