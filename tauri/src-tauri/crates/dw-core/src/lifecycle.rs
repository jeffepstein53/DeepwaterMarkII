//! Whether the window is on screen: the interface reports its webview's visibility (`app.visibility` {visible}) as the
//! window is minimised, hidden or covered, or the app goes to the background on a phone, and as it comes back. The
//! interface's own timers, animations and quote polls already stop meanwhile (ui/core/page.ts); a service that only
//! feeds the screen can wait for the window here (`until_foreground().await`), one that records or alerts keeps going.
//! Each change is also the event `app.visibility` {visible}. The daemon ([`is_daemon`]) is always out of sight.
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::Notify;

static BACKGROUND: AtomicBool = AtomicBool::new(false);
static DAEMON: AtomicBool = AtomicBool::new(false);

/// This process is the background daemon (`Deepwater --daemon`, crates/dw-daemon): no window, data only, while the
/// app is closed. A service can lower its pace or skip what only a screen needs.
pub fn is_daemon() -> bool {
    DAEMON.load(Ordering::Relaxed)
}
/// Set once by the daemon before its registry is installed; it is also never "in the foreground".
pub fn set_daemon() {
    DAEMON.store(true, Ordering::Relaxed);
    BACKGROUND.store(true, Ordering::Relaxed);
}
static BACK: Notify = Notify::const_new();

/// The window is on screen (true until the interface says otherwise).
pub fn foreground() -> bool {
    !BACKGROUND.load(Ordering::Relaxed)
}

/// Waits until the window is on screen (at once when it is).
pub async fn until_foreground() {
    loop {
        let n = BACK.notified();
        if foreground() {
            return;
        }
        n.await;
    }
}

/// From the interface (`app.visibility`).
pub fn set_visible(visible: bool) {
    if BACKGROUND.swap(!visible, Ordering::Relaxed) == visible {
        log::info!("[app] window {}", if visible { "back on screen" } else { "out of sight" });
        crate::events::emit("app.visibility", serde_json::json!({ "visible": visible }));
    }
    if visible {
        BACK.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn waits_for_the_window() {
        super::set_visible(false);
        assert!(!super::foreground());
        let w = tokio::spawn(super::until_foreground());
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert!(!w.is_finished());
        super::set_visible(true);
        tokio::time::timeout(std::time::Duration::from_secs(1), w).await.unwrap().unwrap();
        assert!(super::foreground());
    }
}
