//! Linux: the runner confined by Landlock (files, execution, TCP, abstract sockets, signals) and a seccomp filter (every
//! socket, ptrace, keyrings, io_uring, chmod / chown / xattr / utime / truncate), applied in the child between fork and
//! exec. Everything is prepared in the parent (the Landlock ruleset and its rules, the filter): the child only makes
//! system calls (no allocation after fork in a threaded program), then execs the runner, which inherits the restriction
//! for good (no_new_privs).
//!
//! Allowed: reading the system's libraries (/usr, /lib*, the loader's cache), the runner's own folder and the lib folder
//! beside it (an AppImage's usr/lib), the model file, a few CPU and memory descriptions in /proc and /sys, its own
//! /proc/<pid>, and /dev/null, /dev/zero, /dev/urandom; executing only the runner and its ELF loader. No write anywhere
//! (its answers go to stdout, an inherited pipe). The Linux runner is built CPU-only (no Vulkan / CUDA backend: see
//! dw-llm-helper's CMakeLists), so no GPU device node is needed.
//!
//! Best effort by kernel: Landlock needs 5.13 (and "landlock" among the LSMs); TCP rules 6.7 (ABI 4); abstract-socket and
//! signal scoping 6.12 (ABI 6). Whatever the ABI, the seccomp filter refuses every socket. Without Landlock the runner
//! still gets the filter and no_new_privs, `enforced()` is false and the chat says the runner is not sandboxed.
use std::ffi::CString;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

// <linux/landlock.h>
const CREATE_RULESET_VERSION: u32 = 1 << 0;
const RULE_PATH_BENEATH: libc::c_int = 1;
const FS_EXECUTE: u64 = 1 << 0;
const FS_WRITE_FILE: u64 = 1 << 1;
const FS_READ_FILE: u64 = 1 << 2;
const FS_READ_DIR: u64 = 1 << 3;
const FS_REFER: u64 = 1 << 13; // ABI 2
const FS_TRUNCATE: u64 = 1 << 14; // ABI 3
const FS_IOCTL_DEV: u64 = 1 << 15; // ABI 5
/// The rights a rule on a file (not a folder) may hold.
const FS_FILE_RIGHTS: u64 = FS_EXECUTE | FS_WRITE_FILE | FS_READ_FILE | FS_TRUNCATE | FS_IOCTL_DEV;
const NET_BIND_TCP: u64 = 1 << 0; // ABI 4
const NET_CONNECT_TCP: u64 = 1 << 1;
const SCOPE_ABSTRACT_UNIX_SOCKET: u64 = 1 << 0; // ABI 6
const SCOPE_SIGNAL: u64 = 1 << 1;
const READ: u64 = FS_READ_FILE | FS_READ_DIR;

#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
    handled_access_net: u64,
    scoped: u64,
}

#[repr(C, packed)]
struct PathBeneathAttr {
    allowed_access: u64,
    parent_fd: i32,
}

/// Every file-system right Landlock knows at `abi` (all of them handled: what no rule grants is refused).
fn fs_rights(abi: i32) -> u64 {
    let mut m = (1u64 << 13) - 1; // ABI 1: EXECUTE … MAKE_SYM
    if abi >= 2 {
        m |= FS_REFER;
    }
    if abi >= 3 {
        m |= FS_TRUNCATE;
    }
    if abi >= 5 {
        m |= FS_IOCTL_DEV;
    }
    m
}

/// The kernel's Landlock ABI version, None when it has none (too old, or Landlock not among the enabled LSMs).
pub fn abi() -> Option<i32> {
    static ABI: OnceLock<Option<i32>> = OnceLock::new();
    *ABI.get_or_init(|| {
        let v = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, std::ptr::null::<RulesetAttr>(), 0usize, CREATE_RULESET_VERSION) };
        if v >= 1 {
            log::info!("model runner sandbox: Landlock ABI {v}");
            Some(v as i32)
        } else {
            log::warn!("model runner sandbox: no Landlock on this kernel ({}): the runner gets only the seccomp filter, not confined",
                std::io::Error::last_os_error());
            None
        }
    })
}

/// Seccomp filters can be installed (CONFIG_SECCOMP_FILTER; PR_GET_SECCOMP fails without CONFIG_SECCOMP).
fn seccomp_available() -> bool {
    static S: OnceLock<bool> = OnceLock::new();
    *S.get_or_init(|| {
        let ok = unsafe { libc::prctl(libc::PR_GET_SECCOMP, 0, 0, 0, 0) } >= 0;
        if !ok {
            log::warn!("model runner sandbox: no seccomp on this kernel");
        }
        ok
    })
}

/// The runner is really confined here: Landlock (files, execution) and seccomp (sockets).
pub fn enforced() -> bool {
    abi().is_some() && seccomp_available()
}

/// What the child applies before exec; the ruleset's descriptor must live until the child has exec'd (spawn returned).
pub struct Confinement {
    ruleset: Option<OwnedFd>,
    abi: i32,
    proc_self: CString,
    filter: Option<Vec<libc::sock_filter>>,
}

fn cpath(p: &Path) -> std::io::Result<CString> {
    CString::new(p.as_os_str().as_bytes()).map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))
}

/// A rule giving `access` (within `handled`) beneath `path` (a folder, or a file: then only the file rights).
fn add_rule(ruleset: RawFd, path: &Path, access: u64, handled: u64) -> std::io::Result<()> {
    let c = cpath(path)?;
    let fd = unsafe { libc::open(c.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(fd.as_raw_fd(), &mut st) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let is_dir = st.st_mode & libc::S_IFMT == libc::S_IFDIR;
    let allowed = if is_dir { access } else { access & FS_FILE_RIGHTS } & handled;
    if allowed == 0 {
        return Ok(());
    }
    let attr = PathBeneathAttr { allowed_access: allowed, parent_fd: fd.as_raw_fd() };
    let r = unsafe { libc::syscall(libc::SYS_landlock_add_rule, ruleset, RULE_PATH_BENEATH, &attr as *const PathBeneathAttr, 0u32) };
    if r != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// The ELF loader (PT_INTERP) of a 64-bit little-endian executable, None for a static one or anything unreadable.
pub(crate) fn elf_interpreter(exe: &Path) -> Option<PathBuf> {
    use std::io::Read;
    let mut head = vec![0u8; 64 * 1024];
    let n = std::fs::File::open(exe).ok()?.read(&mut head).ok()?;
    let b = &head[..n];
    if b.len() < 64 || &b[..4] != b"\x7fELF" || b[4] != 2 || b[5] != 1 {
        return None;
    }
    let u16_at = |o: usize| b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as usize);
    let u32_at = |o: usize| b.get(o..o + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap()));
    let u64_at = |o: usize| b.get(o..o + 8).map(|s| u64::from_le_bytes(s.try_into().unwrap()) as usize);
    let (phoff, phentsize, phnum) = (u64_at(0x20)?, u16_at(0x36)?, u16_at(0x38)?);
    for i in 0..phnum {
        let ph = phoff.checked_add(i.checked_mul(phentsize)?)?;
        if u32_at(ph)? == 3 {
            // PT_INTERP: p_offset at 8, p_filesz at 32 (with its NUL)
            let (off, len) = (u64_at(ph + 8)?, u64_at(ph + 32)?);
            let s = b.get(off..off.checked_add(len)?)?;
            let s = s.split(|c| *c == 0).next()?;
            return Some(PathBuf::from(std::ffi::OsStr::from_bytes(s)));
        }
    }
    None
}

/// The ruleset for `program` reading `readable` (canonical paths), and the seccomp filter. An error (a rule that cannot
/// be added on a kernel that has Landlock) stops the start: the runner never runs less confined than `enforced()` says.
pub fn prepare(program: &Path, readable: &[PathBuf]) -> Result<Confinement, String> {
    let filter = if seccomp_available() { Some(seccomp_filter()) } else { None };
    let proc_self = CString::new("/proc/self").unwrap();
    let Some(abi) = abi() else {
        return Ok(Confinement { ruleset: None, abi: 0, proc_self, filter });
    };
    let handled = fs_rights(abi);
    let attr = RulesetAttr {
        handled_access_fs: handled,
        handled_access_net: if abi >= 4 { NET_BIND_TCP | NET_CONNECT_TCP } else { 0 },
        scoped: if abi >= 6 { SCOPE_ABSTRACT_UNIX_SOCKET | SCOPE_SIGNAL } else { 0 },
    };
    let fd = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, &attr as *const RulesetAttr, std::mem::size_of::<RulesetAttr>(), 0u32) };
    if fd < 0 {
        return Err(format!("Landlock ruleset: {}", std::io::Error::last_os_error()));
    }
    let ruleset = unsafe { OwnedFd::from_raw_fd(fd as RawFd) };
    let rs = ruleset.as_raw_fd();
    // what the runner cannot do without: an error stops the start
    let mut must: Vec<(PathBuf, u64)> = vec![(program.to_path_buf(), FS_READ_FILE | FS_EXECUTE)];
    must.extend(readable.iter().map(|p| (p.clone(), FS_READ_FILE)));
    for (p, a) in &must {
        add_rule(rs, p, *a, handled).map_err(|e| format!("Landlock rule for {}: {e}", p.display()))?;
    }
    // the rest when it exists on this system
    let mut may: Vec<(PathBuf, u64)> = vec![];
    for d in ["/usr", "/lib", "/lib64", "/lib32", "/libx32", "/sys/devices/system/cpu", "/sys/devices/system/node"] {
        may.push((d.into(), READ));
    }
    for f in ["/etc/ld.so.cache", "/etc/ld.so.preload", "/proc/cpuinfo", "/proc/meminfo", "/proc/stat", "/dev/zero", "/dev/urandom", "/dev/random"] {
        may.push((f.into(), FS_READ_FILE));
    }
    may.push(("/dev/null".into(), FS_READ_FILE | FS_WRITE_FILE));
    if let Some(dir) = program.parent() {
        if dir != Path::new("/") {
            may.push((dir.to_path_buf(), READ));
        }
        // an AppImage's usr/lib beside usr/bin
        if let Some(lib) = dir.parent().map(|p| p.join("lib")) {
            may.push((lib, READ));
        }
    }
    // the ELF loader is opened as an executable (the kernel checks Landlock's EXECUTE right on it)
    let loaders: Vec<PathBuf> = match elf_interpreter(program) {
        Some(i) => vec![i],
        None => ["/lib64/ld-linux-x86-64.so.2", "/lib/ld-linux-aarch64.so.1", "/lib/ld-linux-x86-64.so.2"].iter().map(PathBuf::from).collect(),
    };
    for l in loaders {
        may.push((l, FS_READ_FILE | FS_EXECUTE));
    }
    for (p, a) in &may {
        if p.exists() {
            if let Err(e) = add_rule(rs, p, *a, handled) {
                log::warn!("model runner sandbox: no rule for {}: {e}", p.display());
            }
        }
    }
    Ok(Confinement { ruleset: Some(ruleset), abi, proc_self, filter })
}

impl Confinement {
    /// The confinement applied by the child of `cmd` before it execs.
    pub fn apply_to(&self, cmd: &mut tokio::process::Command) {
        let rs: Option<RawFd> = self.ruleset.as_ref().map(|f| f.as_raw_fd());
        let handled = fs_rights(self.abi);
        let proc_self = self.proc_self.clone();
        let filter = self.filter.clone();
        // SAFETY: only system calls on memory prepared before the fork (async-signal-safe), no allocation
        unsafe {
            cmd.pre_exec(move || apply_in_child(rs, handled, &proc_self, filter.as_deref()));
        }
    }
}

/// In the child, after fork: every descriptor but stdio closed at exec (a library of the app may have left one
/// inheritable: a socket the runner could use despite the filter), no_new_privs, its own /proc/<pid> added to the
/// ruleset (best effort), Landlock, seccomp.
fn apply_in_child(rs: Option<RawFd>, handled: u64, proc_self: &CString, filter: Option<&[libc::sock_filter]>) -> std::io::Result<()> {
    unsafe {
        const CLOSE_RANGE_CLOEXEC: libc::c_uint = 1 << 2;
        if libc::syscall(libc::SYS_close_range, 3 as libc::c_uint, libc::c_uint::MAX, CLOSE_RANGE_CLOEXEC) != 0 {
            // before Linux 5.11
            let max = libc::sysconf(libc::_SC_OPEN_MAX).clamp(256, 65536) as libc::c_int;
            for fd in 3..max {
                libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
            }
        }
        if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1 as libc::c_ulong, 0 as libc::c_ulong, 0 as libc::c_ulong, 0 as libc::c_ulong) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        if let Some(rs) = rs {
            let fd = libc::open(proc_self.as_ptr(), libc::O_PATH | libc::O_CLOEXEC | libc::O_DIRECTORY);
            if fd >= 0 {
                let attr = PathBeneathAttr { allowed_access: READ & handled, parent_fd: fd };
                libc::syscall(libc::SYS_landlock_add_rule, rs, RULE_PATH_BENEATH, &attr as *const PathBeneathAttr, 0u32);
                libc::close(fd);
            }
            if libc::syscall(libc::SYS_landlock_restrict_self, rs, 0u32) != 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        if let Some(f) = filter {
            let prog = libc::sock_fprog { len: f.len() as libc::c_ushort, filter: f.as_ptr() as *mut libc::sock_filter };
            if libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER as libc::c_ulong, &prog as *const libc::sock_fprog as libc::c_ulong, 0 as libc::c_ulong, 0 as libc::c_ulong) != 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------- seccomp
#[cfg(target_arch = "x86_64")]
const AUDIT_ARCH: u32 = 0xC000_003E;
#[cfg(target_arch = "aarch64")]
const AUDIT_ARCH: u32 = 0xC000_00B7;

/// The system calls refused (EPERM): sockets of every family (network, D-Bus, X11, the app's local servers), tracing
/// and reading other processes, the kernel keyrings, io_uring (it could open sockets without socket()), and changing
/// the mode, owner, extended attributes, times or size of a file by path or descriptor (Landlock covers none of these
/// before ABI 3, and mode / owner / xattr / times never).
#[cfg(target_arch = "x86_64")]
const DENIED: &[u32] = &[
    41,  // socket
    101, // ptrace
    310, 311, // process_vm_readv, process_vm_writev
    248, 249, 250, // add_key, request_key, keyctl
    425, 426, 427, // io_uring_setup, io_uring_enter, io_uring_register
    90, 91, 268, 452, // chmod, fchmod, fchmodat, fchmodat2
    92, 93, 94, 260, // chown, fchown, lchown, fchownat
    188, 189, 190, 197, 198, 199, 463, 466, // setxattr, lsetxattr, fsetxattr, removexattr, lremovexattr, fremovexattr, setxattrat, removexattrat
    132, 235, 261, 280, // utime, utimes, futimesat, utimensat
    76, // truncate
];
#[cfg(target_arch = "aarch64")]
const DENIED: &[u32] = &[
    198, // socket
    117, // ptrace
    270, 271, // process_vm_readv, process_vm_writev
    217, 218, 219, // add_key, request_key, keyctl
    425, 426, 427, // io_uring_setup, io_uring_enter, io_uring_register
    52, 53, 452, // fchmod, fchmodat, fchmodat2
    54, 55, // fchownat, fchown
    5, 6, 7, 14, 15, 16, 463, 466, // setxattr … fremovexattr, setxattrat, removexattrat
    88, // utimensat
    45, // truncate
];

/// The BPF program: another architecture's calls (x86's int 0x80, x32) refused, then DENIED refused, the rest allowed.
pub(crate) fn seccomp_filter() -> Vec<libc::sock_filter> {
    const LD_W_ABS: u16 = 0x20; // BPF_LD | BPF_W | BPF_ABS
    const JEQ_K: u16 = 0x15; // BPF_JMP | BPF_JEQ | BPF_K
    const JGE_K: u16 = 0x35; // BPF_JMP | BPF_JGE | BPF_K
    const RET_K: u16 = 0x06; // BPF_RET | BPF_K
    const ALLOW: u32 = 0x7fff_0000; // SECCOMP_RET_ALLOW
    const DENY: u32 = 0x0005_0000 | libc::EPERM as u32; // SECCOMP_RET_ERRNO | EPERM
    let st = |code, jt, jf, k| libc::sock_filter { code, jt, jf, k };
    let mut f = vec![
        st(LD_W_ABS, 0, 0, 4), // seccomp_data.arch
        st(JEQ_K, 1, 0, AUDIT_ARCH),
        st(RET_K, 0, 0, DENY),
        st(LD_W_ABS, 0, 0, 0), // seccomp_data.nr
    ];
    if cfg!(target_arch = "x86_64") {
        // x32 calls (__X32_SYSCALL_BIT)
        f.push(st(JGE_K, 0, 1, 0x4000_0000));
        f.push(st(RET_K, 0, 0, DENY));
    }
    let n = DENIED.len();
    for (i, nr) in DENIED.iter().enumerate() {
        // to the DENY after the remaining comparisons and the ALLOW
        f.push(st(JEQ_K, (n - i) as u8, 0, *nr));
    }
    f.push(st(RET_K, 0, 0, ALLOW));
    f.push(st(RET_K, 0, 0, DENY));
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    #[test]
    fn filter_jumps_land_on_deny() {
        let f = seccomp_filter();
        let deny = f.len() - 1;
        for (i, ins) in f.iter().enumerate() {
            if ins.code == 0x15 && ins.k != AUDIT_ARCH {
                assert_eq!(i + 1 + ins.jt as usize, deny, "comparison {i}");
            }
        }
        assert_eq!(f[f.len() - 2].k, 0x7fff_0000);
    }

    #[test]
    fn finds_the_loader() {
        let sh = std::fs::canonicalize("/bin/sh").unwrap();
        if let Some(i) = elf_interpreter(&sh) {
            assert!(i.to_string_lossy().contains("ld-"), "{}", i.display());
        }
    }

    /// Runs `bash -c script` confined as the runner (bash standing for it), `readable` granted. (status ok, stdout)
    async fn confined(script: &str, readable: &[PathBuf]) -> (bool, String) {
        let bash = std::fs::canonicalize("/bin/bash").unwrap();
        let conf = prepare(&bash, readable).unwrap();
        let mut cmd = tokio::process::Command::new(&bash);
        cmd.args(["--noprofile", "--norc", "-c", script]).env_clear().env("PATH", "/usr/bin:/bin").current_dir("/")
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        conf.apply_to(&mut cmd);
        let out = cmd.output().await.unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    /// The sandbox really refuses (Linux CI): a home file read or written, another program, the network, a chmod; and
    /// the granted file is read. Skipped (said so) on a kernel without Landlock.
    #[tokio::test]
    async fn sandbox_refuses_home_network_and_programs() {
        if !std::path::Path::new("/bin/bash").exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("dw-sbx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let model = dir.join("model.gguf");
        std::fs::write(&model, "GGUF granted\n").unwrap();
        let secret = dir.join("secret.txt");
        std::fs::write(&secret, "secret\n").unwrap();
        let model = std::fs::canonicalize(&model).unwrap();
        let g = [model.clone()];
        // the network is refused by seccomp whatever the kernel's Landlock
        if seccomp_available() {
            let (ok, _) = confined("exec 3<>/dev/tcp/1.1.1.1/53", &g).await;
            assert!(!ok, "a TCP socket must be refused");
            let (ok, _) = confined("exec 3<>/dev/udp/1.1.1.1/53", &g).await;
            assert!(!ok, "a UDP socket must be refused");
        }
        if abi().is_none() {
            eprintln!("no Landlock on this kernel: file confinement not tested");
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let (ok, out) = confined(&format!("read l < '{}'; echo \"$l\"", model.display()), &g).await;
        assert!(ok && out == "GGUF granted", "the granted model must be readable ({ok}, {out})");
        let (ok, _) = confined(&format!("read l < '{}'", secret.display()), &g).await;
        assert!(!ok, "a file not granted must not be readable");
        let (ok, _) = confined(&format!("echo x > '{}'", dir.join("new.txt").display()), &g).await;
        assert!(!ok && !dir.join("new.txt").exists(), "no file may be written");
        let (ok, _) = confined(&format!("echo x >> '{}'", secret.display()), &g).await;
        assert!(!ok, "no file may be appended to");
        let (ok, _) = confined("/bin/true", &g).await;
        assert!(!ok, "no other program may run");
        let (ok, _) = confined("echo x > /dev/null", &g).await;
        assert!(ok, "/dev/null stays writable");
        let (ok, out) = confined("read l < /proc/self/status && echo ok", &g).await;
        assert!(ok && out.ends_with("ok"), "its own /proc entry is readable ({out})");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
