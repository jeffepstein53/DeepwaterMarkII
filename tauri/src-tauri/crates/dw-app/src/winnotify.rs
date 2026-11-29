//! Windows: Deepwater's icon in the notification area and its alerts (the Qt app's src/platform/WinNotify.cpp). The icon
//! appears with the first alert and goes when the app quits (a quit hook); an alert is the icon's balloon, which Windows
//! shows as a notification, respecting its "do not disturb" (NIIF_RESPECT_QUIET_TIME), silent, since the sound is
//! chime()'s. A click on the alert or on the icon brings the window back and opens the alert's page (event `app.open`
//! {page}, the Qt app's Alerts::openRequested). The sounds: two rising notes for a figure, two falling notes for a data
//! problem (a WAV made here, played from memory).
//!
//! The icon's hidden window lives on a thread of its own with its message loop (Explorer started again: the icon is put
//! back, as the Qt app did on "TaskbarCreated").
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::OnceLock;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    ExtractIconExW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_NONE, NIIF_NOSOUND, NIIF_RESPECT_QUIET_TIME, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, EnumWindows, GetClassNameW, GetMessageW, GetWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, ShowWindow, TranslateMessage, GW_OWNER, HICON, MSG, SW_RESTORE, WINDOW_EX_STYLE, WM_APP, WNDCLASSW,
    WS_OVERLAPPED,
};

const MESSAGE: u32 = WM_APP + 41;
const ID: u32 = 1;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1; // NINF_KEY
const CLASS: PCWSTR = w!("DeepwaterNotify");

static WND: AtomicIsize = AtomicIsize::new(0);
static ADDED: AtomicBool = AtomicBool::new(false);
static TASKBAR: AtomicIsize = AtomicIsize::new(0);
static ICON: AtomicIsize = AtomicIsize::new(0);

/// The page the last alert opens when clicked.
fn page() -> &'static Mutex<String> {
    static P: OnceLock<Mutex<String>> = OnceLock::new();
    P.get_or_init(Default::default)
}

fn hwnd() -> HWND {
    HWND(WND.load(Ordering::SeqCst) as *mut _)
}

fn base() -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd(), uID: ID, ..Default::default() }
}

/// Copies `s` into a fixed wide buffer, cut with "…" when it is too long, NUL-terminated.
fn copy(to: &mut [u16], s: &str) {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    if v.len() >= to.len() {
        v.truncate(to.len() - 2);
        v.push(0x2026);
    }
    to[..v.len()].copy_from_slice(&v);
    to[v.len()] = 0;
}

fn add() {
    if ICON.load(Ordering::SeqCst) == 0 {
        // the small icon of Deepwater's own executable
        if let Ok(exe) = std::env::current_exe() {
            let p: Vec<u16> = exe.as_os_str().to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
            let mut small = HICON::default();
            // SAFETY: a NUL-terminated path and one out handle.
            unsafe { ExtractIconExW(PCWSTR(p.as_ptr()), 0, None, Some(&mut small), 1) };
            ICON.store(small.0 as isize, Ordering::SeqCst);
        }
    }
    let icon = HICON(ICON.load(Ordering::SeqCst) as *mut _);
    let mut d = base();
    d.uFlags = NIF_MESSAGE | NIF_TIP | if icon.is_invalid() { Default::default() } else { NIF_ICON };
    d.uCallbackMessage = MESSAGE;
    d.hIcon = icon;
    copy(&mut d.szTip, "Deepwater");
    // SAFETY: a filled NOTIFYICONDATAW of the right size.
    let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &d) }.as_bool();
    ADDED.store(ok, Ordering::SeqCst);
    if ok {
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: as above.
        let _ = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &d) };
    }
}

/// The window found for this process (Tauri's main window): back from the taskbar, in front.
fn raise_main_window() {
    unsafe extern "system" fn each(w: HWND, lp: LPARAM) -> windows::core::BOOL {
        let mut pid = 0u32;
        // SAFETY: plain queries on a window handle EnumWindows gives.
        unsafe {
            GetWindowThreadProcessId(w, Some(&mut pid));
            if pid != std::process::id() || !IsWindowVisible(w).as_bool() || GetWindow(w, GW_OWNER).map(|o| !o.is_invalid()).unwrap_or(false) {
                return true.into();
            }
            let mut name = [0u16; 64];
            let n = GetClassNameW(w, &mut name).max(0) as usize;
            if String::from_utf16_lossy(&name[..n]) == "DeepwaterNotify" {
                return true.into();
            }
            *(lp.0 as *mut isize) = w.0 as isize;
        }
        false.into() // found: stop
    }
    let mut found: isize = 0;
    // SAFETY: the callback writes the found handle into `found`, alive for the call.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut found as *mut isize as isize)) };
    if found != 0 {
        let w = HWND(found as *mut _);
        // SAFETY: a window of this process.
        unsafe {
            if IsIconic(w).as_bool() {
                let _ = ShowWindow(w, SW_RESTORE);
            }
            let _ = SetForegroundWindow(w);
        }
    }
}

unsafe extern "system" fn proc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if m == MESSAGE {
        let what = (lp.0 as u32) & 0xffff;
        if what == NIN_BALLOONUSERCLICK || what == NIN_SELECT || what == NIN_KEYSELECT {
            raise_main_window();
            let p = page().lock().clone();
            dw_core::events::emit("app.open", serde_json::json!({ "page": p }));
        }
        return LRESULT(0);
    }
    let taskbar = TASKBAR.load(Ordering::SeqCst) as u32;
    if taskbar != 0 && m == taskbar {
        // Explorer started again: the icon is put back
        if ADDED.load(Ordering::SeqCst) {
            add();
        }
        return LRESULT(0);
    }
    // SAFETY: the default handling of a message of this window.
    unsafe { DefWindowProcW(w, m, wp, lp) }
}

/// The hidden window (made once, on its own thread with its message loop), then the icon if it is not there.
fn ready() -> bool {
    static STARTED: OnceLock<bool> = OnceLock::new();
    let started = *STARTED.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<bool>();
        let spawned = std::thread::Builder::new().name("notify-icon".into()).spawn(move || {
            // SAFETY: the usual window class / window / message loop calls of one thread.
            unsafe {
                let inst = GetModuleHandleW(PCWSTR::null()).map(|m| HINSTANCE(m.0)).unwrap_or_default();
                let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: CLASS, ..Default::default() };
                RegisterClassW(&class);
                TASKBAR.store(RegisterWindowMessageW(w!("TaskbarCreated")) as isize, Ordering::SeqCst);
                let Ok(w) = CreateWindowExW(WINDOW_EX_STYLE::default(), CLASS, w!("Deepwater"), WS_OVERLAPPED, 0, 0, 0, 0, None, None, Some(inst), None) else {
                    let _ = tx.send(false);
                    return;
                };
                WND.store(w.0 as isize, Ordering::SeqCst);
                let _ = tx.send(true);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        });
        spawned.is_ok() && rx.recv().unwrap_or(false)
    });
    if !started {
        return false;
    }
    if !ADDED.load(Ordering::SeqCst) {
        add();
    }
    ADDED.load(Ordering::SeqCst)
}

/// Shows an alert as the icon's balloon; false when the icon could not be made (the caller then uses the toast).
pub fn show(title: &str, text: &str, open_page: &str) -> bool {
    if !ready() {
        return false;
    }
    *page().lock() = open_page.to_string();
    let mut d = base();
    d.uFlags = NIF_INFO;
    d.dwInfoFlags = NIIF_NONE | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME; // Windows' "do not disturb" is respected; the sound is chime()'s
    copy(&mut d.szInfoTitle, title);
    copy(&mut d.szInfo, if text.is_empty() { " " } else { text });
    // SAFETY: a filled NOTIFYICONDATAW of the right size.
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) }.as_bool()
}

/// The icon taken away (quit hook).
pub fn remove() {
    if ADDED.swap(false, Ordering::SeqCst) {
        let d = base();
        // SAFETY: as in show().
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &d) };
    }
}

/// Two soft notes, 16-bit mono at 22050 Hz, as a WAV file.
fn wav(f1: f64, f2: f64) -> Vec<u8> {
    const RATE: u32 = 22050;
    const NOTE: usize = 4200;
    let mut pcm = Vec::with_capacity(2 * NOTE * 2);
    for f in [f1, f2] {
        for i in 0..NOTE {
            let t = i as f64 / RATE as f64;
            let env = (i as f64 / 200.0).min(1.0) * (-t * 16.0).exp();
            let s = 9000.0 * env * ((std::f64::consts::TAU * f * t).sin() + 0.25 * (std::f64::consts::TAU * 2.0 * f * t).sin());
            pcm.extend_from_slice(&(s as i16).to_le_bytes());
        }
    }
    let mut h = Vec::with_capacity(44 + pcm.len());
    h.extend_from_slice(b"RIFF");
    h.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    h.extend_from_slice(b"WAVEfmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&1u16.to_le_bytes()); // PCM
    h.extend_from_slice(&1u16.to_le_bytes()); // mono
    h.extend_from_slice(&RATE.to_le_bytes());
    h.extend_from_slice(&(RATE * 2).to_le_bytes());
    h.extend_from_slice(&2u16.to_le_bytes());
    h.extend_from_slice(&16u16.to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    h.extend_from_slice(&pcm);
    h
}

/// Two notes up: a figure; two notes down: something is wrong with the data.
pub fn chime(warning: bool) {
    static UP: OnceLock<Vec<u8>> = OnceLock::new();
    static DOWN: OnceLock<Vec<u8>> = OnceLock::new();
    let sound = if warning { DOWN.get_or_init(|| wav(587.3, 440.0)) } else { UP.get_or_init(|| wav(659.3, 987.8)) };
    // SAFETY: SND_MEMORY reads the WAV from this pointer while it plays (SND_ASYNC): the buffers are static.
    let _ = unsafe { PlaySoundW(PCWSTR(sound.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
}
