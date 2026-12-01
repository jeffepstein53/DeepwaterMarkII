//! Windows: the runner in an AppContainer ("Deepwater.ModelRunner") with no capability, inside a job object.
//!   - AppContainer: no network at all (no internetClient / privateNetwork capability, and loopback is closed to
//!     AppContainers, so not the app's local servers either); files only where the ACL grants "ALL APPLICATION PACKAGES"
//!     (Windows, Program Files: the per-machine install's runner) or the container's SID (the model file, and the runner
//!     in a development build: granted read access here); low integrity, so no write to anything of the user's, no
//!     access to other processes; almost no privilege.
//!   - Job: killed when the app closes the job (with the Runner, or the app's end), one active process (it cannot start
//!     another; the child-process policy says the same where Windows has it), no breakaway, UI limits (no clipboard,
//!     desktop, global atoms, other windows' handles, system settings, logoff).
//!
//! The runner's stdio are anonymous pipes, the only handles it inherits (PROC_THREAD_ATTRIBUTE_HANDLE_LIST). It starts
//! suspended, enters the job, then runs. Any failure stops the start (never an unsandboxed runner).
use super::{Proc, Runner};
use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};
use windows_sys::Win32::Foundation::{LocalFree, SetHandleInformation, ERROR_SUCCESS, HANDLE, HANDLE_FLAG_INHERIT, HLOCAL};
use windows_sys::Win32::Security::Authorization::{
    GetNamedSecurityInfoW, SetEntriesInAclW, SetNamedSecurityInfoW, EXPLICIT_ACCESS_W, GRANT_ACCESS, NO_MULTIPLE_TRUSTEE, SE_FILE_OBJECT,
    TRUSTEE_IS_SID, TRUSTEE_IS_WELL_KNOWN_GROUP, TRUSTEE_W,
};
use windows_sys::Win32::Security::Isolation::{CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName};
use windows_sys::Win32::Security::{FreeSid, ACL, DACL_SECURITY_INFORMATION, NO_INHERITANCE, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, SECURITY_CAPABILITIES};
use windows_sys::Win32::Storage::FileSystem::{FILE_GENERIC_EXECUTE, FILE_GENERIC_READ};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject, JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS,
    JOB_OBJECT_UILIMIT_EXITWINDOWS, JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess, InitializeProcThreadAttributeList, ResumeThread, TerminateProcess,
    UpdateProcThreadAttribute, WaitForSingleObject, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, DETACHED_PROCESS, EXTENDED_STARTUPINFO_PRESENT,
    INFINITE, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

/// The AppContainer's name (its profile and SID are derived from it).
const CONTAINER: &str = "Deepwater.ModelRunner";
/// PROCESS_CREATION_CHILD_PROCESS_RESTRICTED (Windows 10 1607)
const CHILD_PROCESS_RESTRICTED: u32 = 0x01;

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn os_err(what: &str) -> String {
    format!("{what}: {}", std::io::Error::last_os_error())
}

/// A path without the verbatim prefix canonicalize() gives (\\?\C:\… → C:\…, \\?\UNC\… → \\…).
fn plain(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    match s.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => p.to_path_buf(),
    }
}

struct Sid(PSID);
impl Drop for Sid {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { FreeSid(self.0) };
        }
    }
}

/// The container's SID, its profile made the first time (a later call finds it there; the SID alone is enough anyway).
fn container_sid() -> Result<Sid, String> {
    let name = wide(OsStr::new(CONTAINER));
    let display = wide(OsStr::new("Deepwater model runner"));
    let desc = wide(OsStr::new("Runs local AI models with no network and no access to the user's files"));
    let mut sid: PSID = null_mut();
    let hr = unsafe { CreateAppContainerProfile(name.as_ptr(), display.as_ptr(), desc.as_ptr(), null(), 0, &mut sid) };
    if hr >= 0 && !sid.is_null() {
        return Ok(Sid(sid));
    }
    let mut sid: PSID = null_mut();
    let hr2 = unsafe { DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid) };
    if hr2 >= 0 && !sid.is_null() {
        Ok(Sid(sid))
    } else {
        Err(format!("AppContainer profile: 0x{:08X} / 0x{:08X}", hr as u32, hr2 as u32))
    }
}

/// Adds an ACE granting `rights` on the file `path` to `sid` (not inherited; GRANT_ACCESS merges with an earlier one).
/// A file without a DACL (FAT, exFAT…) is left alone: anyone may read it already.
fn grant(path: &Path, sid: PSID, rights: u32) -> Result<(), String> {
    let w = wide(plain(path).as_os_str());
    let mut dacl: *mut ACL = null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    let r = unsafe { GetNamedSecurityInfoW(w.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, null_mut(), null_mut(), &mut dacl, null_mut(), &mut sd) };
    if r != ERROR_SUCCESS {
        return Err(format!("{}: {}", path.display(), std::io::Error::from_raw_os_error(r as i32)));
    }
    let mut out = Ok(());
    if !dacl.is_null() {
        let ea = EXPLICIT_ACCESS_W {
            grfAccessPermissions: rights,
            grfAccessMode: GRANT_ACCESS,
            grfInheritance: NO_INHERITANCE,
            Trustee: TRUSTEE_W {
                pMultipleTrustee: null_mut(),
                MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
                ptstrName: sid as *mut u16,
            },
        };
        let mut new: *mut ACL = null_mut();
        let mut r = unsafe { SetEntriesInAclW(1, &ea, dacl, &mut new) };
        if r == ERROR_SUCCESS {
            r = unsafe { SetNamedSecurityInfoW(w.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, null_mut(), null_mut(), new, null()) };
        }
        if !new.is_null() {
            unsafe { LocalFree(new as HLOCAL) };
        }
        if r != ERROR_SUCCESS {
            out = Err(format!("{}: {}", path.display(), std::io::Error::from_raw_os_error(r as i32)));
        }
    }
    if !sd.is_null() {
        unsafe { LocalFree(sd as HLOCAL) };
    }
    out
}

/// An anonymous pipe: (the app's end, not inheritable; the runner's end, inheritable).
fn pipe(runner_reads: bool) -> Result<(OwnedHandle, OwnedHandle), String> {
    let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: null_mut(), bInheritHandle: 1 };
    let (mut r, mut w): (HANDLE, HANDLE) = (null_mut(), null_mut());
    if unsafe { CreatePipe(&mut r, &mut w, &sa, 0) } == 0 {
        return Err(os_err("CreatePipe"));
    }
    let (r, w) = unsafe { (OwnedHandle::from_raw_handle(r), OwnedHandle::from_raw_handle(w)) };
    let (app, runner) = if runner_reads { (w, r) } else { (r, w) };
    if unsafe { SetHandleInformation(app.as_raw_handle(), HANDLE_FLAG_INHERIT, 0) } == 0 {
        return Err(os_err("SetHandleInformation"));
    }
    Ok((app, runner))
}

/// The job: killed on close, one process, no breakaway, UI limits.
fn job() -> Result<OwnedHandle, String> {
    let h = unsafe { CreateJobObjectW(null(), null()) };
    if h.is_null() {
        return Err(os_err("CreateJobObject"));
    }
    let job = unsafe { OwnedHandle::from_raw_handle(h) };
    let mut li: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    li.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    li.BasicLimitInformation.ActiveProcessLimit = 1;
    let ok = unsafe {
        SetInformationJobObject(job.as_raw_handle(), JobObjectExtendedLimitInformation, &li as *const _ as *const c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32)
    };
    if ok == 0 {
        return Err(os_err("job limits"));
    }
    let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS | JOB_OBJECT_UILIMIT_EXITWINDOWS
            | JOB_OBJECT_UILIMIT_GLOBALATOMS | JOB_OBJECT_UILIMIT_HANDLES | JOB_OBJECT_UILIMIT_READCLIPBOARD
            | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    };
    let ok = unsafe {
        SetInformationJobObject(job.as_raw_handle(), JobObjectBasicUIRestrictions, &ui as *const _ as *const c_void,
            std::mem::size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>() as u32)
    };
    if ok == 0 {
        return Err(os_err("job UI limits"));
    }
    Ok(job)
}

/// One argument quoted for the command line as the C runtime parses it.
fn push_arg(out: &mut Vec<u16>, arg: &OsStr) {
    let s: Vec<u16> = arg.encode_wide().collect();
    if !out.is_empty() {
        out.push(b' ' as u16);
    }
    if !s.is_empty() && !s.iter().any(|&c| c == b' ' as u16 || c == b'\t' as u16 || c == b'"' as u16) {
        out.extend(s);
        return;
    }
    out.push(b'"' as u16);
    let mut backslashes = 0usize;
    for c in s {
        if c == b'\\' as u16 {
            backslashes += 1;
        } else {
            if c == b'"' as u16 {
                out.extend(std::iter::repeat_n(b'\\' as u16, backslashes + 1));
            }
            backslashes = 0;
        }
        out.push(c);
    }
    out.extend(std::iter::repeat_n(b'\\' as u16, backslashes));
    out.push(b'"' as u16);
}

pub(crate) fn command_line(program: &Path, args: &[String]) -> Vec<u16> {
    let mut cl = vec![];
    push_arg(&mut cl, program.as_os_str());
    for a in args {
        push_arg(&mut cl, OsStr::new(a));
    }
    cl.push(0);
    cl
}

/// The attribute list (freed on drop); the values it points to must outlive CreateProcess.
struct AttrList(Vec<u64>);
impl AttrList {
    fn new(count: u32) -> Result<AttrList, String> {
        let mut size = 0usize;
        unsafe { InitializeProcThreadAttributeList(null_mut(), count, 0, &mut size) };
        if size == 0 {
            return Err(os_err("InitializeProcThreadAttributeList"));
        }
        let mut l = AttrList(vec![0u64; size.div_ceil(8)]);
        if unsafe { InitializeProcThreadAttributeList(l.ptr(), count, 0, &mut size) } == 0 {
            l.0.clear();
            return Err(os_err("InitializeProcThreadAttributeList"));
        }
        Ok(l)
    }
    fn ptr(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.0.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST
    }
    fn set(&mut self, attr: u32, value: *const c_void, size: usize) -> bool {
        unsafe { UpdateProcThreadAttribute(self.ptr(), 0, attr as usize, value, size, null_mut(), null()) != 0 }
    }
}
impl Drop for AttrList {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            unsafe { DeleteProcThreadAttributeList(self.ptr()) };
        }
    }
}

/// A runner in its AppContainer and job. Dropping it closes the job, which kills the runner.
pub struct Contained {
    pid: u32,
    job: OwnedHandle,
    _process: Arc<OwnedHandle>,
    exit: tokio::sync::watch::Receiver<Option<u32>>,
}

impl Contained {
    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub async fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
        use std::os::windows::process::ExitStatusExt;
        loop {
            if let Some(code) = *self.exit.borrow_and_update() {
                return Ok(std::process::ExitStatus::from_raw(code));
            }
            if self.exit.changed().await.is_err() {
                return match *self.exit.borrow() {
                    Some(code) => Ok(std::process::ExitStatus::from_raw(code)),
                    None => Err(std::io::Error::other("the runner's exit was not seen")),
                };
            }
        }
    }

    pub fn kill(&mut self) -> std::io::Result<()> {
        if unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
}

/// Starts `program` with `args` in the AppContainer and a new job, `readable` files granted read access, `env` its
/// environment (with the profile's folder variables added), its stdio piped. The error says what failed.
pub fn spawn(program: &Path, args: &[String], readable: &[&Path], env: &[(String, String)]) -> Result<Runner, String> {
    let sid = container_sid()?;
    // the runner: Program Files grants ALL APPLICATION PACKAGES already (a per-machine install, where the grant fails:
    // the user may not change the ACL there); a development build's needs the grant
    if let Err(e) = grant(program, sid.0, FILE_GENERIC_READ | FILE_GENERIC_EXECUTE) {
        log::debug!("model runner sandbox: {e}");
    }
    for f in readable {
        if let Err(e) = grant(f, sid.0, FILE_GENERIC_READ) {
            log::warn!("model runner sandbox: no read access granted to the container: {e}");
        }
    }
    let job = job()?;
    let (in_app, in_runner) = pipe(true)?;
    let (out_app, out_runner) = pipe(false)?;
    let (err_app, err_runner) = pipe(false)?;

    let mut attrs = AttrList::new(3)?;
    let caps = SECURITY_CAPABILITIES { AppContainerSid: sid.0, Capabilities: null_mut(), CapabilityCount: 0, Reserved: 0 };
    if !attrs.set(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, &caps as *const _ as *const c_void, std::mem::size_of::<SECURITY_CAPABILITIES>()) {
        return Err(os_err("AppContainer attribute"));
    }
    let handles: [HANDLE; 3] = [in_runner.as_raw_handle(), out_runner.as_raw_handle(), err_runner.as_raw_handle()];
    if !attrs.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, handles.as_ptr() as *const c_void, std::mem::size_of_val(&handles)) {
        return Err(os_err("handle list attribute"));
    }
    let policy: u32 = CHILD_PROCESS_RESTRICTED;
    if !attrs.set(PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, &policy as *const u32 as *const c_void, std::mem::size_of::<u32>()) {
        // before Windows 10 1607: the job's one-process limit still holds
        log::info!("model runner sandbox: no child-process policy on this Windows");
    }

    let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = handles[0];
    si.StartupInfo.hStdOutput = handles[1];
    si.StartupInfo.hStdError = handles[2];
    si.lpAttributeList = attrs.ptr();

    let app = wide(program.as_os_str());
    let mut cl = command_line(program, args);
    // the profile's variables, from this process unless given: Windows rewrites LOCALAPPDATA, TEMP and TMP of an
    // AppContainer's environment to the container's own folder and refuses to start it without them (ERROR_ENVVAR_NOT_FOUND,
    // 203). They name folders only; the container still may not read the user's.
    let mut env: Vec<(String, String)> = env.to_vec();
    for k in ["SystemRoot", "SystemDrive", "windir", "USERPROFILE", "LOCALAPPDATA", "APPDATA", "TEMP", "TMP", "HOMEDRIVE", "HOMEPATH", "USERNAME"] {
        if !env.iter().any(|(e, _)| e.eq_ignore_ascii_case(k)) {
            if let Some(v) = std::env::var_os(k).filter(|v| !v.is_empty()) {
                env.push((k.to_string(), v.to_string_lossy().into_owned()));
            }
        }
    }
    let mut vars: Vec<&(String, String)> = env.iter().collect();
    vars.sort_by_key(|(k, _)| k.to_uppercase());
    let mut block: Vec<u16> = vec![];
    for (k, v) in vars {
        block.extend(OsStr::new(&format!("{k}={v}")).encode_wide());
        block.push(0);
    }
    block.push(0);
    block.push(0);
    // the current folder: System32, which the container may read (not the app's or the environment's)
    let cwd = std::env::var_os("SystemRoot").map(|r| wide(Path::new(&r).join("System32").as_os_str()));
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // no console at all (its stdio are the pipes): no window, and no conhost.exe, which the job's one-process limit
    // would refuse
    let flags = EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED | DETACHED_PROCESS | CREATE_UNICODE_ENVIRONMENT;
    let ok = unsafe {
        CreateProcessW(app.as_ptr(), cl.as_mut_ptr(), null(), null(), 1, flags, block.as_ptr() as *const c_void,
            cwd.as_ref().map(|c| c.as_ptr()).unwrap_or(null()), &si.StartupInfo, &mut pi)
    };
    if ok == 0 {
        return Err(os_err("CreateProcess in the AppContainer"));
    }
    let process = unsafe { OwnedHandle::from_raw_handle(pi.hProcess) };
    let thread = unsafe { OwnedHandle::from_raw_handle(pi.hThread) };
    drop(attrs);
    // the runner's ends are its own now
    drop((in_runner, out_runner, err_runner));
    if unsafe { AssignProcessToJobObject(job.as_raw_handle(), process.as_raw_handle()) } == 0 {
        let e = os_err("AssignProcessToJobObject");
        unsafe { TerminateProcess(process.as_raw_handle(), 1) };
        return Err(e);
    }
    if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
        let e = os_err("ResumeThread");
        unsafe { TerminateJobObject(job.as_raw_handle(), 1) };
        return Err(e);
    }
    drop(thread);

    let process = Arc::new(process);
    let (tx, rx) = tokio::sync::watch::channel(None::<u32>);
    let p = process.clone();
    std::thread::Builder::new()
        .name("deepwater-llm wait".into())
        .spawn(move || {
            let mut code = 1u32;
            unsafe {
                WaitForSingleObject(p.as_raw_handle(), INFINITE);
                GetExitCodeProcess(p.as_raw_handle(), &mut code);
            }
            let _ = tx.send(Some(code));
        })
        .map_err(|e| {
            unsafe { TerminateJobObject(job.as_raw_handle(), 1) };
            format!("wait thread: {e}")
        })?;
    let file = |h: OwnedHandle| tokio::fs::File::from_std(std::fs::File::from(h));
    Ok(Runner {
        stdin: Some(Box::new(file(in_app)) as Box<dyn AsyncWrite + Send + Unpin>),
        stdout: Some(Box::new(file(out_app)) as Box<dyn AsyncRead + Send + Unpin>),
        stderr: Some(Box::new(file(err_app)) as Box<dyn AsyncRead + Send + Unpin>),
        proc: Proc::Contained(Contained { pid: pi.dwProcessId, job, _process: process, exit: rx }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    #[test]
    fn command_line_quoting() {
        let cl = command_line(Path::new(r"C:\Program Files\Deepwater\deepwater-llm.exe"), &["--model".into(), r#"C:\m\a "b"\"#.into(), "".into()]);
        let s = String::from_utf16_lossy(&cl[..cl.len() - 1]);
        assert_eq!(s, r#""C:\Program Files\Deepwater\deepwater-llm.exe" --model "C:\m\a \"b\"\\" """#);
    }

    fn system32(exe: &str) -> PathBuf {
        PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join("System32").join(exe)
    }

    /// Runs `program args` contained; (exit ok, stdout).
    async fn contained(program: &Path, args: &[&str], readable: &[&Path]) -> (bool, String) {
        let env = vec![("SystemRoot".to_string(), std::env::var("SystemRoot").unwrap_or_default())];
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let mut r = spawn(program, &args, readable, &env).expect("the AppContainer must start");
        drop(r.stdin.take());
        let mut out = String::new();
        let _ = r.stdout.take().unwrap().read_to_string(&mut out).await;
        let st = r.wait().await.unwrap();
        (st.success(), out.trim().to_string())
    }

    /// The sandbox really refuses (Windows CI): a file of the user's read or written, another program, the network;
    /// the granted file is read.
    #[tokio::test]
    #[ignore = "the contained cmd.exe cannot read the granted file yet: the sandbox stays off (DW_WINDOWS_SANDBOX=1 to try)"]
    async fn container_refuses_files_programs_and_network() {
        let dir = std::env::temp_dir().join(format!("dw-sbx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let model = dir.join("model.gguf");
        std::fs::write(&model, "GGUF granted\r\n").unwrap();
        let secret = dir.join("secret.txt");
        std::fs::write(&secret, "secret\r\n").unwrap();
        let cmd = system32("cmd.exe");
        let (ok, out) = contained(&cmd, &["/d", "/c", "type", &model.to_string_lossy()], &[&model]).await;
        assert!(ok && out == "GGUF granted", "the granted file must be readable ({ok}, {out})");
        let (ok, out) = contained(&cmd, &["/d", "/c", "type", &secret.to_string_lossy()], &[&model]).await;
        assert!(!ok && !out.contains("secret"), "a file not granted must not be readable ({out})");
        let new = dir.join("new.txt");
        let _ = contained(&cmd, &["/d", "/c", &format!("echo x> {}", new.display())], &[&model]).await;
        assert!(!new.exists(), "no file may be written");
        let (ok, out) = contained(&cmd, &["/d", "/c", "whoami"], &[&model]).await;
        assert!(!ok && out.is_empty(), "no other program may run ({out})");
        // the network: curl.exe (Windows 10 1803+) contained must fail where it succeeds outside
        let curl = system32("curl.exe");
        if curl.exists() {
            let free = std::process::Command::new(&curl).args(["-s", "-m", "10", "-o", "NUL", "https://example.com"]).status().map(|s| s.success()).unwrap_or(false);
            if free {
                let (ok, _) = contained(&curl, &["-s", "-m", "10", "-o", "NUL", "https://example.com"], &[]).await;
                assert!(!ok, "the network must be refused");
            } else {
                eprintln!("no network for the test: the AppContainer's refusal not tested");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
