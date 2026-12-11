//! The Squawk TERMINAL TV player page, served from a real http origin (the Qt app's NativeTv: WKWebView loaded the
//! page under https://deepwater-terminal.com/tv/, and on Windows the Charts local API served it at
//! http://localhost:<port>/squawk-tv).
//!
//! Why: YouTube's embed player refuses a page whose origin is not http(s) with error 153 (measured in the Qt app with
//! about:blank). The Tauri window runs under tauri://localhost on macOS, iOS and Linux, so an embed placed straight in
//! the app page gets that error. The pane puts an <iframe> on `http://127.0.0.1:<port>/squawk-tv?channel=<id>` instead:
//! this page holds the YouTube player (the IFrame API, as Qt's page) and relays its messages ("ready", "state:<n>",
//! "error:<n>") to the app page with postMessage({dwTv: text}).
//!
//! The server listens on the loopback interface only, on a port the system picks, and answers this one path (GET).
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// The port of the page server, started on first use (None: it could not listen, or this platform has no use for it).
async fn port() -> Option<u16> {
    static PORT: tokio::sync::OnceCell<Option<u16>> = tokio::sync::OnceCell::const_new();
    *PORT.get_or_init(start).await
}

async fn start() -> Option<u16> {
    let l = match tokio::net::TcpListener::bind(("127.0.0.1", 0)).await {
        Ok(l) => l,
        Err(e) => {
            log::warn!("[squawk-tv] no local player page: {e}");
            return None;
        }
    };
    let port = l.local_addr().ok()?.port();
    tokio::spawn(async move {
        // a failing accept (out of file handles; iOS taking a suspended app's socket back) waits, longer each time: it
        // was retried at once, a worker spinning at 100%
        let mut pause_ms = 100u64;
        loop {
            let (mut s, peer) = match l.accept().await {
                Ok(x) => {
                    pause_ms = 100;
                    x
                }
                Err(e) => {
                    if pause_ms == 100 {
                        log::warn!("[squawk-tv] local player page: {e}");
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(pause_ms)).await;
                    pause_ms = (pause_ms * 2).min(10_000);
                    continue;
                }
            };
            if !peer.ip().is_loopback() {
                continue;
            }
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let mut n = 0;
                // the request line and headers (a GET has no body)
                while n < buf.len() {
                    match tokio::time::timeout(std::time::Duration::from_secs(5), s.read(&mut buf[n..])).await {
                        Ok(Ok(0)) | Err(_) | Ok(Err(_)) => break,
                        Ok(Ok(k)) => {
                            n += k;
                            if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
                                break;
                            }
                        }
                    }
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let target = req.lines().next().and_then(|l| l.strip_prefix("GET ")).and_then(|l| l.split(' ').next()).unwrap_or("");
                let (status, body) = match respond(target, port) {
                    Some(html) => ("200 OK", html),
                    None => ("404 Not Found", String::new()),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: strict-origin-when-cross-origin\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(head.as_bytes()).await;
                let _ = s.write_all(body.as_bytes()).await;
                let _ = s.shutdown().await;
            });
        }
    });
    log::info!("[squawk-tv] player page at http://127.0.0.1:{port}/squawk-tv");
    Some(port)
}

/// A YouTube channel id ("UC…"): letters, digits, '-' and '_' only (it goes into the page).
fn valid_channel(c: &str) -> bool {
    !c.is_empty() && c.len() <= 64 && c.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn respond(target: &str, port: u16) -> Option<String> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != "/squawk-tv" {
        return None;
    }
    let channel = query.split('&').find_map(|kv| kv.strip_prefix("channel="))?;
    valid_channel(channel).then(|| page(channel, &format!("http://127.0.0.1:{port}")))
}

/// The player page (the Qt app's TvPane::load page), its messages sent to the app page instead of WKWebView's handler.
pub fn page(channel: &str, origin: &str) -> String {
    let origin_enc: String = origin.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><meta name="referrer" content="strict-origin-when-cross-origin">
<style>html,body{{margin:0;height:100%;background:#000;overflow:hidden}}iframe{{position:absolute;left:0;top:0;width:100%;height:100%;border:0}}</style>
</head><body><iframe id="v" allow="autoplay; encrypted-media; picture-in-picture; fullscreen" allowfullscreen referrerpolicy="strict-origin-when-cross-origin"
 src="https://www.youtube.com/embed/live_stream?channel={channel}&autoplay=1&mute=1&playsinline=1&rel=0&enablejsapi=1&origin={origin_enc}"></iframe>
<script>
function send(s){{ try {{ parent.postMessage(JSON.stringify({{dwTv: s}}), '*'); }} catch (e) {{}} }}
function onYouTubeIframeAPIReady(){{ new YT.Player('v',{{events:{{
  onReady:function(e){{ e.target.mute(); e.target.playVideo(); send('ready'); }},
  onStateChange:function(e){{ send('state:'+e.data); }},
  onError:function(e){{ send('error:'+e.data); }} }}}}); }}
window.addEventListener('message', function(e){{
  if (e.source !== parent) return;
  var d; try {{ d = JSON.parse(e.data); }} catch (x) {{ return; }}
  var p = window.YT && YT.get && YT.get('v');
  if (d && d.dwTvCommand && p && p[d.dwTvCommand]) p[d.dwTvCommand]();
}});
</script>
<script src="https://www.youtube.com/iframe_api" onerror="send('error:api')"></script></body></html>"#
    )
}

/// `squawk.tvPage` {channel} → the player page's URL on the local http origin, or None (no local server: the pane
/// falls back to an embed in the app page when the app page itself is http(s), else says the player cannot run).
/// Android keeps the embed in the app page: its window is already on http://tauri.localhost, and its web view may
/// refuse clear-text loads to 127.0.0.1.
pub async fn page_url(channel: &str) -> Option<String> {
    if cfg!(target_os = "android") || !valid_channel(channel) {
        return None;
    }
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    port().await.map(|p| format!("http://127.0.0.1:{p}/squawk-tv?channel={channel}&n={n}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_player_path() {
        assert!(respond("/squawk-tv?channel=UCIALMKvObZNtJ6AmdCLP7Lg&n=1", 5000).unwrap().contains("origin=http%3A%2F%2F127.0.0.1%3A5000"));
        assert!(respond("/squawk-tv?channel=<script>", 5000).is_none());
        assert!(respond("/other?channel=UC1", 5000).is_none());
        assert!(respond("/squawk-tv", 5000).is_none());
    }

    #[tokio::test]
    async fn serves_the_page_over_http() {
        let url = page_url("UCIALMKvObZNtJ6AmdCLP7Lg").await.expect("a local page");
        let rest = url.strip_prefix("http://127.0.0.1:").unwrap();
        let (port, path) = rest.split_once('/').unwrap();
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port.parse::<u16>().unwrap())).await.unwrap();
        s.write_all(format!("GET /{path} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").as_bytes()).await.unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        assert!(out.starts_with("HTTP/1.1 200 OK"), "{out}");
        assert!(out.contains("live_stream?channel=UCIALMKvObZNtJ6AmdCLP7Lg"));
    }
}
