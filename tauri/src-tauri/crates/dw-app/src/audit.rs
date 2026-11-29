//! What the self-test and the dev audits need from Rust (ui/shell/selftest.ts, ui/shell/audit.ts): the on-device OCR
//! on a page pdf.js rendered, the audits' report files (only inside the folder given by --layout-audit / --perf-audit),
//! and the process's CPU time and memory (the Qt app's PerfAudit cpuSeconds / rssMB).
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;

#[derive(Deserialize)]
pub struct Png {
    /// The PNG's bytes.
    pub png: Vec<u8>,
}

/// The recognised lines ({text, x, y, w, h}, box in image units 0..1) and whether this build has an OCR at all.
pub async fn ocr(a: Png) -> anyhow::Result<Value> {
    let lines = tokio::task::spawn_blocking(move || dw_economy::ocr::recognize(&a.png)).await?;
    let lines: Vec<Value> = lines.into_iter().map(|l| json!({ "text": l.text, "x": l.x, "y": l.y, "w": l.w, "h": l.h })).collect();
    Ok(json!({ "available": dw_economy::ocr::AVAILABLE, "lines": lines }))
}

#[derive(Deserialize)]
pub struct Write {
    /// "layout" or "perf": the audit whose folder the file goes to.
    pub audit: String,
    /// A file name in that folder (report.txt, perf.tsv).
    pub name: String,
    pub text: String,
}

/// The folder an audit was started with (DW_LAYOUT_AUDIT / DW_PERF_AUDIT, set from the flags), if it runs.
fn folder(audit: &str) -> Option<PathBuf> {
    let var = match audit {
        "layout" => "DW_LAYOUT_AUDIT",
        "perf" => "DW_PERF_AUDIT",
        _ => return None,
    };
    std::env::var(var).ok().filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub fn write(a: Write) -> anyhow::Result<String> {
    let Some(dir) = folder(&a.audit) else { anyhow::bail!("no {} audit is running", a.audit) };
    let plain = !a.name.is_empty() && a.name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '@')) && !a.name.starts_with('.');
    anyhow::ensure!(plain, "a file name in the audit's folder");
    std::fs::create_dir_all(&dir)?;
    let f = dir.join(&a.name);
    dw_core::paths::write_atomic(&f, a.text.as_bytes())?;
    Ok(f.display().to_string())
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Process {
    /// User + system CPU seconds of this process (every thread); None where not measured.
    pub cpu_sec: Option<f64>,
    /// Resident memory in MB; None where not measured.
    pub rss_mb: Option<f64>,
}

pub fn process() -> Process {
    Process { cpu_sec: cpu_seconds(), rss_mb: rss_mb() }
}

#[cfg(unix)]
fn cpu_seconds() -> Option<f64> {
    // SAFETY: getrusage fills the struct it is given.
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) } != 0 {
        return None;
    }
    let t = |v: libc::timeval| v.tv_sec as f64 + v.tv_usec as f64 / 1e6;
    Some(t(u.ru_utime) + t(u.ru_stime))
}
#[cfg(not(unix))]
fn cpu_seconds() -> Option<f64> {
    None
}

#[cfg(target_os = "linux")]
fn rss_mb() -> Option<f64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: f64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    // SAFETY: sysconf has no preconditions.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as f64;
    Some(pages * page / (1024.0 * 1024.0))
}
#[cfg(target_os = "macos")]
fn rss_mb() -> Option<f64> {
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().ok()?;
    let kb: f64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
    Some(kb / 1024.0)
}
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn rss_mb() -> Option<f64> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn audit_files_stay_in_their_folder() {
        let dir = std::env::temp_dir().join(format!("dw-audit-{}", std::process::id()));
        std::env::set_var("DW_PERF_AUDIT", &dir);
        let w = |name: &str| super::write(super::Write { audit: "perf".into(), name: name.into(), text: "x".into() });
        assert!(w("perf.tsv").is_ok());
        assert!(w("../escape.txt").is_err());
        assert!(w("/etc/x").is_err());
        assert!(super::write(super::Write { audit: "layout".into(), name: "report.txt".into(), text: "x".into() }).is_err());
        assert!(super::process().cpu_sec.unwrap_or(1.0) > 0.0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
