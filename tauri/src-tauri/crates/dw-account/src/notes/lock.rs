//! Locked notes, as in Apple Notes: one password for every locked note of the folder. A locked note's blocks and its
//! attached files are encrypted on disk; its title, dates, pin and folder are not (the list shows the title and a lock).
//!
//! Keys. The password is never stored. Argon2id turns it and a random salt into a key-encryption key, which opens the
//! data keys kept wrapped (encrypted) in `<data>/notes/lock.json` {v, m, t, p, salt, hint, current, keys: [{id, key}]}.
//! A wrong password fails the wrapped keys' authentication tag: that is the check, there is no other verifier. A note
//! or file is encrypted with the `current` data key and says which key (its 16-hex id): changing the password makes a
//! new data key, writes lock.json with every key wrapped by the new password, then encrypts every locked note and file
//! again with the new key and drops the old ones. A crash in between leaves a lock.json whose new password opens both
//! keys, and the next unlock finishes the work.
//!
//! Cipher: XChaCha20-Poly1305 (random 24-byte nonces, constant time without AES hardware: phones too). Additional data
//! binds each sealed text to its place (`note:<id>`, `file:<note>/<name>`, `key:<id>`): one cannot be moved onto another.
//!
//! The session. Unlocking opens every locked note until "Lock now", the app's quit, or 15 minutes without use (any read
//! or save of a locked note, or `notes.lock.touch` from the page while one is shown). The data keys live in this
//! process's memory only (wiped when dropped), never in the page. Each change of state is the event `notes.lock`
//! {unlocked}.
use super::LOCK;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use zeroize::{Zeroize, Zeroizing};

const FILE: &str = "lock.json";
/// How long an unlocked session lasts without use.
pub const IDLE: Duration = Duration::from_secs(15 * 60);
/// The start of an encrypted attached file: then the key's id (8 bytes), the nonce (24), the ciphertext.
pub const MAGIC: &[u8; 6] = b"DWLK1\0";
const NONCE: usize = 24;
/// Argon2id's memory (KiB), passes, lanes: RFC 9106's second choice (64 MiB, 3 passes). A test uses the least.
#[cfg(not(test))]
const KDF: (u32, u32, u32) = (64 * 1024, 3, 1);
#[cfg(test)]
const KDF: (u32, u32, u32) = (64, 1, 1);

type Key = Zeroizing<[u8; 32]>;

#[derive(Serialize, Deserialize, Clone)]
struct Wrapped {
    id: String,
    /// base64: nonce, then the data key encrypted with the password's key.
    key: String,
}
#[derive(Serialize, Deserialize, Clone)]
struct LockFile {
    v: u32,
    m: u32,
    t: u32,
    p: u32,
    /// base64, 16 bytes.
    salt: String,
    #[serde(default)]
    hint: String,
    current: String,
    keys: Vec<Wrapped>,
}

struct Session {
    keys: HashMap<String, Key>,
    current: String,
    used: Instant,
}
/// The unlocked sessions, by notes folder (one in the app; the tests' folders each have theirs).
static SESSIONS: Mutex<Option<HashMap<PathBuf, Session>>> = Mutex::new(None);

fn b64() -> &'static base64::engine::GeneralPurpose {
    &base64::engine::general_purpose::STANDARD
}
fn random<const N: usize>() -> anyhow::Result<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("no random numbers: {e}"))?;
    Ok(b)
}
fn new_id() -> anyhow::Result<String> {
    Ok(hex::encode(random::<8>()?))
}

/// The password's key: Argon2id of the password and salt.
fn derive(password: &str, salt: &[u8], (m, t, p): (u32, u32, u32)) -> anyhow::Result<Key> {
    let params = argon2::Params::new(m, t, p, Some(32)).map_err(|e| anyhow::anyhow!("key derivation: {e}"))?;
    let a = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut k = Zeroizing::new([0u8; 32]);
    a.hash_password_into(password.as_bytes(), salt, k.as_mut()).map_err(|e| anyhow::anyhow!("key derivation: {e}"))?;
    Ok(k)
}

/// `plain` encrypted with `key`, bound to `aad`: the nonce, then the ciphertext and its tag.
pub fn seal(key: &[u8; 32], aad: &str, plain: &[u8]) -> anyhow::Result<Vec<u8>> {
    let c = XChaCha20Poly1305::new_from_slice(key).map_err(|_| anyhow::anyhow!("bad key"))?;
    let n = random::<NONCE>()?;
    let ct = c.encrypt(&XNonce::from(n), Payload { msg: plain, aad: aad.as_bytes() }).map_err(|_| anyhow::anyhow!("encryption failed"))?;
    Ok([n.as_slice(), &ct].concat())
}
/// What `seal` sealed, if `key` and `aad` are the ones it was sealed with and nothing was changed.
pub fn open(key: &[u8; 32], aad: &str, sealed: &[u8]) -> anyhow::Result<Zeroizing<Vec<u8>>> {
    anyhow::ensure!(sealed.len() > NONCE, "damaged encrypted data");
    let c = XChaCha20Poly1305::new_from_slice(key).map_err(|_| anyhow::anyhow!("bad key"))?;
    let n: [u8; NONCE] = sealed[..NONCE].try_into()?;
    c.decrypt(&XNonce::from(n), Payload { msg: &sealed[NONCE..], aad: aad.as_bytes() })
        .map(Zeroizing::new)
        .map_err(|_| anyhow::anyhow!("wrong key or damaged encrypted data"))
}

fn read_file(dir: &Path) -> Option<LockFile> {
    serde_json::from_slice(&std::fs::read(dir.join(FILE)).ok()?).ok()
}
fn write_file(dir: &Path, f: &LockFile) -> anyhow::Result<()> {
    dw_core::paths::create_private_dir_all(dir)?;
    dw_core::paths::write_atomic_private(&dir.join(FILE), &serde_json::to_vec(f)?)?;
    Ok(())
}
/// The data keys of the file, opened with the password: None for a wrong password.
fn unwrap_keys(f: &LockFile, password: &str) -> anyhow::Result<Option<HashMap<String, Key>>> {
    let salt = b64().decode(&f.salt)?;
    let kek = derive(password, &salt, (f.m, f.t, f.p))?;
    let mut out = HashMap::new();
    for w in &f.keys {
        let Ok(k) = open(&kek, &format!("key:{}", w.id), &b64().decode(&w.key)?) else { return Ok(None) };
        anyhow::ensure!(k.len() == 32, "damaged key");
        let mut key = Zeroizing::new([0u8; 32]);
        key.copy_from_slice(&k);
        out.insert(w.id.clone(), key);
    }
    Ok(Some(out))
}
/// A lock file holding `keys`, wrapped by the password's key (a new salt).
fn wrap_keys(password: &str, hint: &str, current: &str, keys: &HashMap<String, Key>) -> anyhow::Result<LockFile> {
    let salt = random::<16>()?;
    let kek = derive(password, &salt, KDF)?;
    let mut ids: Vec<&String> = keys.keys().collect();
    ids.sort();
    let keys = ids
        .into_iter()
        .map(|id| Ok(Wrapped { id: id.clone(), key: b64().encode(seal(&kek, &format!("key:{id}"), keys[id].as_ref())?) }))
        .collect::<anyhow::Result<Vec<_>>>()?;
    Ok(LockFile { v: 1, m: KDF.0, t: KDF.1, p: KDF.2, salt: b64().encode(salt), hint: hint.trim().to_string(), current: current.to_string(), keys })
}

fn set_session(dir: &Path, s: Option<Session>) {
    let unlocked = s.is_some();
    let changed = {
        let mut g = SESSIONS.lock();
        let m = g.get_or_insert_with(HashMap::new);
        let was = m.contains_key(dir);
        match s {
            Some(s) => {
                m.insert(dir.to_path_buf(), s);
            }
            None => {
                m.remove(dir); // the keys are wiped as they drop
            }
        }
        was != unlocked
    };
    if changed {
        dw_core::events::emit("notes.lock", serde_json::json!({ "unlocked": unlocked }));
    }
}
/// The session's key `id` (None: locked, or the key is not one of the file's), counted as a use. A session idle for
/// 15 minutes ends here, if the timer did not end it first.
pub fn key(dir: &Path, id: Option<&str>) -> Option<(String, Key)> {
    let mut expired = false;
    let out = {
        let mut g = SESSIONS.lock();
        let m = g.get_or_insert_with(HashMap::new);
        match m.get_mut(dir) {
            Some(s) if s.used.elapsed() >= IDLE => {
                expired = true;
                None
            }
            Some(s) => {
                s.used = Instant::now();
                let id = id.unwrap_or(&s.current).to_string();
                s.keys.get(&id).map(|k| (id, k.clone()))
            }
            None => None,
        }
    };
    if expired {
        set_session(dir, None);
    }
    out
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Status {
    /// A password was set (some note was locked once).
    pub set: bool,
    /// The locked notes are open for this session.
    pub unlocked: bool,
    pub hint: String,
}
pub fn status(dir: &Path) -> Status {
    let f = read_file(dir);
    let unlocked = f.is_some() && SESSIONS.lock().as_ref().and_then(|m| m.get(dir)).is_some_and(|s| s.used.elapsed() < IDLE);
    Status { set: f.is_some(), unlocked, hint: f.map(|f| f.hint).unwrap_or_default() }
}

fn check_new(password: &str, hint: &str) -> anyhow::Result<()> {
    anyhow::ensure!(!password.is_empty() && password.chars().count() <= 1000, "the password cannot be empty");
    anyhow::ensure!(hint.trim() != password.trim(), "the hint cannot be the password");
    anyhow::ensure!(hint.chars().count() <= 200, "the hint is too long");
    Ok(())
}

/// The password chosen the first time a note is locked; the session is then unlocked.
pub fn setup(dir: &Path, mut password: String, hint: &str) -> anyhow::Result<Status> {
    let r = (|| {
        check_new(&password, hint)?;
        let _g = LOCK.lock();
        anyhow::ensure!(read_file(dir).is_none(), "a password is already set");
        let id = new_id()?;
        let keys = HashMap::from([(id.clone(), Zeroizing::new(random::<32>()?))]);
        write_file(dir, &wrap_keys(&password, hint, &id, &keys)?)?;
        set_session(dir, Some(Session { keys, current: id, used: Instant::now() }));
        Ok(status(dir))
    })();
    password.zeroize();
    r
}

/// The locked notes opened for the session: false for a wrong password. A password change left half done (a crash) is
/// finished.
pub fn unlock(dir: &Path, mut password: String) -> anyhow::Result<bool> {
    let r = (|| {
        let Some(f) = read_file(dir) else { anyhow::bail!("no password is set") };
        let Some(keys) = unwrap_keys(&f, &password)? else { return Ok(false) };
        anyhow::ensure!(keys.contains_key(&f.current), "damaged lock file");
        set_session(dir, Some(Session { keys, current: f.current, used: Instant::now() }));
        rekey(dir, &password, &f.hint);
        Ok(true)
    })();
    password.zeroize();
    r
}

/// The session ends: every locked note is locked again.
pub fn lock_now(dir: &Path) {
    set_session(dir, None);
}
/// Every session ends (the app quits).
pub fn lock_all() {
    if let Some(m) = SESSIONS.lock().as_mut() {
        m.clear();
    }
}
/// The sessions idle for 15 minutes end (the timer, every half minute).
pub fn expire() {
    let idle: Vec<PathBuf> = SESSIONS.lock().as_ref().map(|m| m.iter().filter(|(_, s)| s.used.elapsed() >= IDLE).map(|(d, _)| d.clone()).collect()).unwrap_or_default();
    for d in idle {
        set_session(&d, None);
    }
}
/// The page's user is at work in a locked note: the session goes on.
pub fn touch(dir: &Path) {
    let _ = key(dir, None);
}

/// A new password (and hint), the old one given: false when the old one is wrong. Every locked note and file is
/// encrypted again with a new key.
pub fn change(dir: &Path, mut old: String, mut password: String, hint: &str) -> anyhow::Result<bool> {
    let r = (|| {
        check_new(&password, hint)?;
        {
            let _g = LOCK.lock();
            let Some(f) = read_file(dir) else { anyhow::bail!("no password is set") };
            let Some(mut keys) = unwrap_keys(&f, &old)? else { return Ok(false) };
            let id = new_id()?;
            keys.insert(id.clone(), Zeroizing::new(random::<32>()?));
            // first every key under the new password: whatever happens next, it opens all the notes
            write_file(dir, &wrap_keys(&password, hint, &id, &keys)?)?;
            set_session(dir, Some(Session { keys, current: id, used: Instant::now() }));
        }
        rekey(dir, &password, hint);
        Ok(true)
    })();
    old.zeroize();
    password.zeroize();
    r
}

/// Every locked note and file sealed with the current key (`reseal_all`); when all are, the older keys leave the lock
/// file (the password is at hand: an unlock or a change). What fails is kept for the next unlock.
fn rekey(dir: &Path, password: &str, hint: &str) {
    match super::reseal_all(dir) {
        Ok(0) => {}
        Ok(n) => {
            log::warn!("[notes] {n} locked notes could not be encrypted with the current key");
            return;
        }
        Err(e) => {
            log::warn!("[notes] the locked notes' current key: {e}");
            return;
        }
    }
    let _g = LOCK.lock();
    if read_file(dir).is_some_and(|f| f.keys.len() <= 1) {
        return;
    }
    let Some((id, k)) = key(dir, None) else { return };
    let keys = HashMap::from([(id.clone(), k)]);
    match wrap_keys(password, hint, &id, &keys).and_then(|f| write_file(dir, &f)) {
        Ok(()) => {
            if let Some(s) = SESSIONS.lock().as_mut().and_then(|m| m.get_mut(dir)) {
                s.keys.retain(|k, _| *k == id);
            }
        }
        Err(e) => log::warn!("[notes] the lock file: {e}"),
    }
}

// ---- sealing what the notes store ----

/// An attached file as stored for a locked note: MAGIC, the key's id, the sealed bytes.
pub fn seal_file(dir: &Path, note: &str, name: &str, plain: &[u8]) -> anyhow::Result<Vec<u8>> {
    let Some((id, k)) = key(dir, None) else { anyhow::bail!("the locked notes are locked") };
    let ct = seal(&k, &format!("file:{note}/{name}"), plain)?;
    Ok([MAGIC.as_slice(), &hex::decode(&id)?, &ct].concat())
}
pub fn is_sealed_file(b: &[u8]) -> bool {
    b.starts_with(MAGIC)
}
/// The id of the key a stored file was sealed with.
pub fn file_key(b: &[u8]) -> Option<String> {
    b.get(MAGIC.len()..MAGIC.len() + 8).map(hex::encode)
}
/// A stored file's bytes, opened when sealed (the session must be unlocked).
pub fn open_file(dir: &Path, note: &str, name: &str, b: Vec<u8>) -> anyhow::Result<Zeroizing<Vec<u8>>> {
    if !is_sealed_file(&b) {
        return Ok(Zeroizing::new(b));
    }
    let id = file_key(&b).ok_or_else(|| anyhow::anyhow!("damaged file"))?;
    let Some((_, k)) = key(dir, Some(&id)) else { anyhow::bail!("the locked notes are locked") };
    open(&k, &format!("file:{note}/{name}"), &b[MAGIC.len() + 8..])
}
/// A note's blocks sealed: (key id, base64).
pub fn seal_blocks(dir: &Path, note: &str, blocks: &[serde_json::Value]) -> anyhow::Result<(String, String)> {
    let Some((id, k)) = key(dir, None) else { anyhow::bail!("the locked notes are locked") };
    let plain = Zeroizing::new(serde_json::to_vec(blocks)?);
    Ok((id, b64().encode(seal(&k, &format!("note:{note}"), &plain)?)))
}
/// A note's sealed blocks opened: None while locked.
pub fn open_blocks(dir: &Path, note: &str, key_id: &str, sealed: &str) -> anyhow::Result<Option<Vec<serde_json::Value>>> {
    let Some((_, k)) = key(dir, Some(key_id)) else { return Ok(None) };
    let plain = open(&k, &format!("note:{note}"), &b64().decode(sealed)?)?;
    Ok(Some(serde_json::from_slice(&plain)?))
}
/// The current key's id, while unlocked.
pub fn current(dir: &Path) -> Option<String> {
    key(dir, None).map(|(id, _)| id)
}

/// A test's session made older (as if unused for `d`).
#[cfg(test)]
pub fn age(dir: &Path, d: Duration) {
    if let Some(s) = SESSIONS.lock().as_mut().and_then(|m| m.get_mut(dir)) {
        s.used = s.used.checked_sub(d).unwrap_or(s.used);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_and_opens() {
        let k = [7u8; 32];
        let s = seal(&k, "note:a", b"secret words").unwrap();
        assert!(!s.windows(6).any(|w| w == b"secret"));
        assert_eq!(open(&k, "note:a", &s).unwrap().as_slice(), b"secret words");
        // another place, another key, a changed byte: refused
        assert!(open(&k, "note:b", &s).is_err());
        assert!(open(&[8u8; 32], "note:a", &s).is_err());
        let mut bad = s.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(open(&k, "note:a", &bad).is_err());
        assert!(open(&k, "note:a", &s[..10]).is_err());
        // a new nonce each time
        assert_ne!(seal(&k, "note:a", b"x").unwrap(), seal(&k, "note:a", b"x").unwrap());
    }

    #[test]
    fn password_opens_the_keys() {
        let d = std::env::temp_dir().join(format!("dw-notes-lockfile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert!(!status(&d).set);
        assert!(setup(&d, String::new(), "").is_err());
        assert!(setup(&d, "tulip".into(), "tulip").is_err()); // the hint cannot be the password
        let s = setup(&d, "tulip".into(), "a flower").unwrap();
        assert_eq!(s, Status { set: true, unlocked: true, hint: "a flower".into() });
        assert!(setup(&d, "other".into(), "").is_err()); // once
        let raw = std::fs::read_to_string(d.join(FILE)).unwrap();
        assert!(!raw.contains("tulip"));
        lock_now(&d);
        assert!(!status(&d).unlocked);
        assert!(key(&d, None).is_none());
        assert!(!unlock(&d, "Tulip".into()).unwrap());
        assert!(unlock(&d, "tulip".into()).unwrap());
        assert!(key(&d, None).is_some());
        // 15 minutes without use: locked again (on the next use, or by the timer)
        age(&d, IDLE + Duration::from_secs(1));
        assert!(key(&d, None).is_none());
        assert!(!status(&d).unlocked);
        assert!(unlock(&d, "tulip".into()).unwrap());
        age(&d, IDLE + Duration::from_secs(1));
        expire();
        assert!(!status(&d).unlocked);
        let _ = std::fs::remove_dir_all(&d);
    }
}
