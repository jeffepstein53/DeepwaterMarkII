//! The Notes tab's notes (ui/pages/notes): one file per note, `<data>/notes/<id>.json`, written atomically, owner only
//! on Unix (the user's own writing). The daily backup copies the folder with the rest of the data. A note is
//! {id, title, created, updated, blocks, pinned, folder, deleted}; its blocks (paragraphs, drawings) are the
//! interface's: kept as they come.
//!
//! What the list changes (pinned, its folder, in the trash since) is the note's metadata, changed by `notes.meta` only:
//! `notes.save`, which the editor calls half a second after each change, keeps the metadata on disk, so that an edit
//! under way never puts back an older pin or folder. A deleted note stays in its file with `deleted` (milliseconds) for
//! 30 days ("Recently Deleted"), then the list takes it away for good.
//!
//! A note's attached files (images, PDFs) are `<data>/notes/files/<note id>/<sha-256, 16 hex>.<ext>`: the same file
//! attached twice is kept once. They go with their note when it is deleted for good; one no block uses any more is
//! taken away when the note is next opened, a day after it was written (an undo of the same day still finds it).
//!
//! The folders are `<data>/notes/folders.list.json` ([{id, name, parent}], "" for the top; its name cannot be a note's).
//! Deleting a folder sends its notes, and those of the folders in it, to Recently Deleted; a note restored from there
//! whose folder is gone goes back to the top.
//!
//! RPC methods `notes.list`, `notes.get`, `notes.save`, `notes.meta`, `notes.delete` (for good), `notes.trash.empty`,
//! `notes.folders`, `notes.folders.save`, `notes.folders.delete`, `notes.file.put`, `notes.file.put_path`,
//! `notes.file.get`, `notes.file.path`, `notes.lock.status`, `notes.lock.setup`, `notes.lock.unlock`, `notes.lock.lock`,
//! `notes.lock.change`, `notes.lock.touch`, `notes.lock.note` (ui/api/notes.ts).
//!
//! A locked note (`locked`, as in Apple Notes; notes/lock.rs has the keys and the session) keeps its title and metadata
//! in the clear, its blocks sealed (`sealed`, base64, `key` the id of the key) and its attached files sealed too. Every
//! path that writes a note or a file seals it when the note is locked, or refuses while the notes are locked: nothing of
//! a locked note is ever written in the clear. The list gets no text of a locked note (no preview, search or tags);
//! `notes.get` gives its blocks only while the notes are unlocked (else none, with `locked` set).
pub mod lock;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// A note's file may not grow past this (a drawing is a list of points: thousands of strokes stay far below).
const MAX_BYTES: usize = 16 << 20;
/// How long a deleted note can be put back.
pub const TRASH_MS: i64 = 30 * 24 * 3600 * 1000;
/// The plain text the list gets of each note (search, preview, tags): at most this many characters.
const TEXT_CHARS: usize = 50_000;
const FOLDERS: &str = "folders.list.json";

/// Writes one at a time (a save and a delete of the same note never cross).
static LOCK: Mutex<()> = Mutex::new(());

fn folder() -> PathBuf {
    dw_core::paths::data("notes")
}
fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// An id the interface made: letters, digits, "-" and "_" only, so that it can only name a file of the folder.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn file(dir: &Path, id: &str) -> anyhow::Result<PathBuf> {
    anyhow::ensure!(valid_id(id), "bad note id");
    Ok(dir.join(format!("{id}.json")))
}

fn is_false(b: &bool) -> bool {
    !*b
}
fn is_zero(v: &i64) -> bool {
    *v == 0
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Note {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub created: i64,
    #[serde(default)]
    pub updated: i64,
    #[serde(default)]
    pub blocks: Vec<Value>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub pinned: bool,
    /// The folder's id, "" at the top.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
    /// When it was deleted (milliseconds), 0 when it is not.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub deleted: i64,
    /// Locked with the notes' password: its blocks are `sealed` on disk (metadata: `notes.lock.note` changes it).
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    /// On disk only: a locked note's blocks, encrypted (base64), and the id of their key.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sealed: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// In `notes.get`'s answer only (never read, never on disk): a locked note given without its blocks, the notes being
    /// locked. The page shows its lock screen, and never takes the missing blocks for an empty note.
    #[serde(skip_deserializing, skip_serializing_if = "is_false")]
    pub closed: bool,
}

/// A note in the list: its plain text instead of its blocks.
#[derive(Serialize)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub created: i64,
    pub updated: i64,
    pub pinned: bool,
    pub folder: String,
    pub deleted: i64,
    /// Its paragraphs' text, one per line (the start of it for a very long note); none for a locked note.
    pub text: String,
    #[serde(skip_serializing_if = "is_false")]
    pub locked: bool,
}

/// The texts of a block: a paragraph's, a table's rows (cells joined by " | "), a file's name.
fn texts_of(b: &Value) -> Vec<String> {
    let text = |v: &Value| v.get("text").and_then(Value::as_str).unwrap_or_default().to_string();
    match b.get("type").and_then(Value::as_str) {
        Some("text") => vec![text(b)],
        Some("table") => b
            .get("rows")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(Value::as_array).map(|r| r.iter().map(text).collect::<Vec<_>>().join(" | ")).collect())
            .unwrap_or_default(),
        Some("file") => b.get("name").and_then(Value::as_str).map(|n| vec![n.to_string()]).unwrap_or_default(),
        _ => vec![],
    }
}

/// The text of a note's paragraphs and tables, one per line, cut at TEXT_CHARS characters.
fn plain_text(blocks: &[Value]) -> String {
    let mut out = String::new();
    let mut n = 0;
    for t in blocks.iter().flat_map(texts_of) {
        if !out.is_empty() {
            out.push('\n');
            n += 1;
        }
        for c in t.chars() {
            if n >= TEXT_CHARS {
                return out;
            }
            out.push(c);
            n += 1;
        }
    }
    out
}

fn read(p: &Path) -> Option<Note> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}
fn write(dir: &Path, n: &Note) -> anyhow::Result<()> {
    let p = file(dir, &n.id)?;
    let bytes = serde_json::to_vec(n)?;
    anyhow::ensure!(bytes.len() <= MAX_BYTES, "note too large");
    dw_core::paths::create_private_dir_all(dir)?;
    dw_core::paths::write_atomic_private(&p, &bytes)?;
    Ok(())
}

/// Every note of the folder, newest first (by creation), those in the trash too (`deleted`). A note deleted more than
/// 30 days ago is taken away for good. A file that cannot be read is left out, never touched.
pub fn list(dir: &Path) -> Vec<Entry> {
    list_at(dir, now_ms())
}
fn list_at(dir: &Path, now: i64) -> Vec<Entry> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut out: Vec<Entry> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let id = p.file_stem()?.to_str()?.to_string();
            if p.extension()? != "json" || !valid_id(&id) {
                return None;
            }
            let n = read(&p)?;
            if n.deleted > 0 && now - n.deleted > TRASH_MS {
                let _g = LOCK.lock();
                // read again under the lock: restored in the meantime, it stays
                if read(&p).is_some_and(|m| m.deleted > 0 && now - m.deleted > TRASH_MS) && std::fs::remove_file(&p).is_ok() {
                    remove_files(dir, &id);
                }
                return None;
            }
            let text = if n.locked { String::new() } else { plain_text(&n.blocks) };
            Some(Entry { text, id, title: n.title, created: n.created, updated: n.updated, pinned: n.pinned, folder: n.folder, deleted: n.deleted, locked: n.locked })
        })
        .collect();
    out.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| a.id.cmp(&b.id)));
    out
}

pub fn get(dir: &Path, id: &str) -> anyhow::Result<Option<Note>> {
    let p = file(dir, id)?;
    match std::fs::read(&p) {
        Ok(b) => {
            let mut n: Note = serde_json::from_slice(&b)?;
            n.id = id.to_string();
            // a locked note's blocks while unlocked, none while locked (and its files are never judged unused then)
            if !n.locked || opened(dir, &mut n)? {
                unused_files(dir, &n, std::time::Duration::from_secs(86_400));
            } else {
                n.closed = true;
                n.blocks.clear();
            }
            n.sealed.clear();
            n.key.clear();
            Ok(Some(n))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// A locked note's sealed blocks opened in place (`n.blocks`): false while the notes are locked.
fn opened(dir: &Path, n: &mut Note) -> anyhow::Result<bool> {
    if n.sealed.is_empty() {
        return Ok(true);
    }
    let Some(b) = lock::open_blocks(dir, &n.id, &n.key, &n.sealed)? else { return Ok(false) };
    n.blocks = b;
    n.sealed.clear();
    n.key.clear();
    Ok(true)
}
/// A locked note's blocks sealed in place (refused while the notes are locked).
fn seal_note(dir: &Path, n: &mut Note) -> anyhow::Result<()> {
    let (key, sealed) = lock::seal_blocks(dir, &n.id, &n.blocks)?;
    n.blocks.clear();
    n.key = key;
    n.sealed = sealed;
    Ok(())
}

/// The note's title and blocks written; its metadata stays as it is on disk (a new note's is taken as it comes, never
/// locked). A locked note's blocks are sealed, or the save refused while the notes are locked.
pub fn save(dir: &Path, n: &Note) -> anyhow::Result<()> {
    let p = file(dir, &n.id)?;
    let _g = LOCK.lock();
    let mut out = Note { locked: false, sealed: String::new(), key: String::new(), ..n.clone() };
    if let Some(old) = read(&p) {
        out.pinned = old.pinned;
        out.folder = old.folder;
        out.deleted = old.deleted;
        out.locked = old.locked;
    }
    if out.locked {
        seal_note(dir, &mut out)?;
    }
    write(dir, &out)
}

/// A change of metadata: pinned, its folder ("" the top), deleted (true: to the trash, now; false: back from it).
#[derive(Deserialize, Default)]
pub struct Meta {
    pub id: String,
    pub pinned: Option<bool>,
    pub folder: Option<String>,
    pub deleted: Option<bool>,
}
pub fn meta(dir: &Path, m: &Meta) -> anyhow::Result<()> {
    let p = file(dir, &m.id)?;
    let _g = LOCK.lock();
    let Some(mut n) = read(&p) else { anyhow::bail!("no such note") };
    let folders = read_folders(dir);
    if let Some(v) = m.pinned {
        n.pinned = v;
    }
    if let Some(f) = &m.folder {
        anyhow::ensure!(f.is_empty() || folders.iter().any(|x| &x.id == f), "no such folder");
        n.folder = f.clone();
    }
    match m.deleted {
        Some(true) => n.deleted = now_ms(),
        Some(false) => {
            n.deleted = 0;
            if !n.folder.is_empty() && !folders.iter().any(|x| x.id == n.folder) {
                n.folder.clear();
            }
        }
        None => {}
    }
    write(dir, &n)
}

/// A note taken away for good.
pub fn delete(dir: &Path, id: &str) -> anyhow::Result<()> {
    let p = file(dir, id)?;
    let _g = LOCK.lock();
    match std::fs::remove_file(p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => {
            remove_files(dir, id);
            Ok(())
        }
    }
}

/// Every note of the trash taken away for good.
pub fn empty_trash(dir: &Path) -> anyhow::Result<usize> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Ok(0) };
    let _g = LOCK.lock();
    let mut n = 0;
    for e in rd.flatten() {
        let p = e.path();
        let ok = p.extension().is_some_and(|x| x == "json") && p.file_stem().and_then(|s| s.to_str()).is_some_and(valid_id);
        if ok && read(&p).is_some_and(|m| m.deleted > 0) && std::fs::remove_file(&p).is_ok() {
            if let Some(id) = p.file_stem().and_then(|s| s.to_str()) {
                remove_files(dir, id);
            }
            n += 1;
        }
    }
    Ok(n)
}

// ---- attached files ----

/// A file attached to a note may not be larger than this.
pub const FILE_MAX: usize = 25 << 20;

fn files_dir(dir: &Path, note: &str) -> anyhow::Result<PathBuf> {
    anyhow::ensure!(valid_id(note), "bad note id");
    Ok(dir.join("files").join(note))
}
/// A stored file's name: 16 hex digits and one of the extensions taken.
fn valid_file(f: &str) -> bool {
    let Some((h, ext)) = f.split_once('.') else { return false };
    h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) && kind_of_ext(ext).is_some()
}
fn kind_of_ext(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        _ => return None,
    })
}
/// The kind of file the bytes are (by their first bytes, never by the name given): its extension.
fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("gif")
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("webp")
    } else if b.starts_with(b"%PDF-") {
        Some("pdf")
    } else {
        None
    }
}
fn remove_files(dir: &Path, note: &str) {
    if let Ok(d) = files_dir(dir, note) {
        let _ = std::fs::remove_dir_all(d);
    }
}
/// The files of the note no block uses any more, written more than `age` ago, taken away.
fn unused_files(dir: &Path, n: &Note, age: std::time::Duration) {
    let Ok(d) = files_dir(dir, &n.id) else { return };
    let Ok(rd) = std::fs::read_dir(&d) else { return };
    let used: Vec<&str> = n.blocks.iter().filter_map(|b| b.get("file").and_then(Value::as_str)).collect();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|el| el >= age);
        if !used.contains(&name.as_str()) && old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Stored {
    pub file: String,
    pub mime: String,
    pub size: usize,
}
/// A file attached to a note: an image (PNG, JPEG, GIF, WebP) or a PDF, 25 MB at most.
pub fn put_file(dir: &Path, note: &str, bytes: &[u8]) -> anyhow::Result<Stored> {
    use sha2::{Digest, Sha256};
    anyhow::ensure!(bytes.len() <= FILE_MAX, "file too large (25 MB at most)");
    let Some(ext) = sniff(bytes) else { anyhow::bail!("not an image (PNG, JPEG, GIF, WebP) nor a PDF") };
    let d = files_dir(dir, note)?;
    let name = format!("{}.{ext}", &hex::encode(Sha256::digest(bytes))[..16]);
    let p = d.join(&name);
    // under the lock: a note being locked meanwhile gets its new file sealed, never in the clear
    let _g = LOCK.lock();
    if !p.exists() {
        let locked = read(&file(dir, note)?).is_some_and(|n| n.locked);
        let stored = if locked { lock::seal_file(dir, note, &name, bytes)? } else { bytes.to_vec() };
        dw_core::paths::create_private_dir_all(&d)?;
        dw_core::paths::write_atomic_private(&p, &stored)?;
    }
    Ok(Stored { file: name, mime: kind_of_ext(ext).unwrap_or_default().to_string(), size: bytes.len() })
}
/// Where a note's file is (it must be there).
pub fn file_path(dir: &Path, note: &str, f: &str) -> anyhow::Result<PathBuf> {
    anyhow::ensure!(valid_file(f), "bad file name");
    let p = files_dir(dir, note)?.join(f);
    anyhow::ensure!(p.is_file(), "no such file");
    Ok(p)
}
/// A note's file, opened when it is sealed (a locked note's: the notes must be unlocked).
pub fn read_file(dir: &Path, note: &str, f: &str) -> anyhow::Result<zeroize::Zeroizing<Vec<u8>>> {
    lock::open_file(dir, note, f, std::fs::read(file_path(dir, note, f)?)?)
}
/// Where a note's file is, to open it in the system's viewer: never a sealed one (the viewer would get ciphertext, and
/// no clear copy of a locked note's file is written anywhere).
pub fn viewer_path(dir: &Path, note: &str, f: &str) -> anyhow::Result<PathBuf> {
    use std::io::Read;
    let p = file_path(dir, note, f)?;
    let mut head = [0u8; 6];
    let n = std::fs::File::open(&p)?.read(&mut head)?;
    anyhow::ensure!(!lock::is_sealed_file(&head[..n]), "a locked note's file opens in the note only");
    Ok(p)
}

// ---- locked notes (notes/lock.rs) ----

/// Each attached file of the note whose first bytes (the seal's mark and key id) `needs` given to `f` (its name, its
/// bytes): what it returns is written in its place (None: left as it is). The first error stops. Only the files to
/// change are read whole (an unlock looks at every note's).
fn rewrite_files(dir: &Path, note: &str, needs: impl Fn(&[u8]) -> bool, f: impl Fn(&str, Vec<u8>) -> anyhow::Result<Option<Vec<u8>>>) -> anyhow::Result<()> {
    use std::io::Read;
    let Ok(rd) = std::fs::read_dir(files_dir(dir, note)?) else { return Ok(()) };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !valid_file(&name) {
            continue;
        }
        let mut head = Vec::with_capacity(lock::MAGIC.len() + 8);
        std::fs::File::open(e.path())?.take((lock::MAGIC.len() + 8) as u64).read_to_end(&mut head)?;
        if !needs(&head) {
            continue;
        }
        if let Some(b) = f(&name, std::fs::read(e.path())?)? {
            dw_core::paths::write_atomic_private(&e.path(), &b)?;
        }
    }
    Ok(())
}
/// Whether a stored file (its first bytes) is sealed with that key.
fn sealed_with(b: &[u8], key: &str) -> bool {
    lock::is_sealed_file(b) && lock::file_key(b).as_deref() == Some(key)
}
/// A stored file as a locked note keeps it: sealed with the current key (None: it already is).
fn file_sealed(dir: &Path, note: &str, name: &str, b: Vec<u8>, current: &str) -> anyhow::Result<Option<Vec<u8>>> {
    if sealed_with(&b, current) {
        return Ok(None);
    }
    let plain = lock::open_file(dir, note, name, b)?;
    Ok(Some(lock::seal_file(dir, note, name, &plain)?))
}
/// A stored file in the clear (None: it already is).
fn file_opened(dir: &Path, note: &str, name: &str, b: Vec<u8>) -> anyhow::Result<Option<Vec<u8>>> {
    if !lock::is_sealed_file(&b) {
        return Ok(None);
    }
    Ok(Some(lock::open_file(dir, note, name, b)?.to_vec()))
}

/// A note locked (its files, then its blocks, sealed with the current key) or its lock removed (its blocks, then its
/// files, written in the clear). The notes must be unlocked. A crash between the two steps never leaves a locked
/// note's blocks or files in the clear (the next unlock tidies what is left: `reseal_all`).
pub fn set_locked(dir: &Path, id: &str, on: bool) -> anyhow::Result<()> {
    let p = file(dir, id)?;
    let Some(current) = lock::current(dir) else { anyhow::bail!("the locked notes are locked") };
    let _g = LOCK.lock();
    let Some(mut n) = read(&p) else { anyhow::bail!("no such note") };
    if n.locked == on {
        return Ok(());
    }
    if on {
        rewrite_files(dir, id, |h| !sealed_with(h, &current), |name, b| file_sealed(dir, id, name, b, &current))?;
        n.locked = true;
        seal_note(dir, &mut n)?;
        write(dir, &n)
    } else {
        anyhow::ensure!(opened(dir, &mut n)?, "the locked notes are locked");
        n.locked = false;
        write(dir, &n)?;
        rewrite_files(dir, id, lock::is_sealed_file, |name, b| file_opened(dir, id, name, b))
    }
}

/// Every note and file as its note's lock says, with the current key: a locked note's blocks or files sealed with an
/// older key (a password change) or left in the clear (a crash while locking) sealed again, an unlocked note's sealed
/// files opened (a crash while removing a lock). Returns how many notes could not be done.
pub(crate) fn reseal_all(dir: &Path) -> anyhow::Result<usize> {
    let Some(current) = lock::current(dir) else { anyhow::bail!("the locked notes are locked") };
    let Ok(rd) = std::fs::read_dir(dir) else { return Ok(0) };
    let mut left = 0;
    for e in rd.flatten() {
        let p = e.path();
        let Some(id) = p.file_stem().and_then(|s| s.to_str()).map(str::to_string) else { continue };
        if p.extension().is_none_or(|x| x != "json") || !valid_id(&id) {
            continue;
        }
        let _g = LOCK.lock();
        let Some(mut n) = read(&p) else { continue };
        let r = (|| -> anyhow::Result<()> {
            if n.locked {
                rewrite_files(dir, &id, |h| !sealed_with(h, &current), |name, b| file_sealed(dir, &id, name, b, &current))?;
                if n.key != current {
                    anyhow::ensure!(opened(dir, &mut n)?, "locked");
                    seal_note(dir, &mut n)?;
                    write(dir, &Note { id: id.clone(), ..n.clone() })?;
                }
                Ok(())
            } else {
                rewrite_files(dir, &id, lock::is_sealed_file, |name, b| file_opened(dir, &id, name, b))
            }
        })();
        if let Err(e) = r {
            log::warn!("[notes] {id}: {e}");
            left += 1;
        }
    }
    Ok(left)
}

// ---- folders ----

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
pub struct Folder {
    pub id: String,
    pub name: String,
    /// The folder it is in, "" at the top.
    #[serde(default)]
    pub parent: String,
}

pub fn read_folders(dir: &Path) -> Vec<Folder> {
    std::fs::read(dir.join(FOLDERS)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
/// The folders, in the order given: ids valid and distinct, names 1 to 100 characters, each parent one of them, no
/// folder inside itself.
pub fn save_folders(dir: &Path, l: &[Folder]) -> anyhow::Result<()> {
    anyhow::ensure!(l.len() <= 1000, "too many folders");
    for f in l {
        anyhow::ensure!(valid_id(&f.id), "bad folder id");
        let name = f.name.trim();
        anyhow::ensure!(!name.is_empty() && name.chars().count() <= 100, "bad folder name");
        anyhow::ensure!(l.iter().filter(|x| x.id == f.id).count() == 1, "folder twice");
        anyhow::ensure!(f.parent.is_empty() || l.iter().any(|x| x.id == f.parent), "no such parent folder");
        // up the parents: never back to itself
        let (mut at, mut steps) = (f.parent.clone(), 0);
        while !at.is_empty() {
            anyhow::ensure!(at != f.id && steps <= l.len(), "folder inside itself");
            at = l.iter().find(|x| x.id == at).map(|x| x.parent.clone()).unwrap_or_default();
            steps += 1;
        }
    }
    let out: Vec<Folder> = l.iter().map(|f| Folder { name: f.name.trim().to_string(), ..f.clone() }).collect();
    let _g = LOCK.lock();
    dw_core::paths::create_private_dir_all(dir)?;
    dw_core::paths::write_atomic_private(&dir.join(FOLDERS), &serde_json::to_vec(&out)?)?;
    Ok(())
}
/// The folder and the folders in it taken away; their notes go to the trash. Returns how many notes went.
pub fn delete_folder(dir: &Path, id: &str) -> anyhow::Result<usize> {
    let l = read_folders(dir);
    let mut gone: Vec<String> = vec![id.to_string()];
    let mut i = 0;
    while i < gone.len() {
        let p = gone[i].clone();
        gone.extend(l.iter().filter(|f| f.parent == p).map(|f| f.id.clone()));
        i += 1;
    }
    let now = now_ms();
    let mut moved = 0;
    {
        let _g = LOCK.lock();
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else { continue };
                if p.extension().is_none_or(|x| x != "json") || !valid_id(stem) {
                    continue;
                }
                if let Some(mut n) = read(&p).filter(|n| gone.contains(&n.folder)) {
                    if n.deleted == 0 {
                        n.deleted = now;
                        moved += 1;
                    }
                    write(dir, &Note { id: stem.to_string(), ..n })?;
                }
            }
        }
    }
    save_folders(dir, &l.into_iter().filter(|f| !gone.contains(&f.id)).collect::<Vec<_>>())?;
    Ok(moved)
}

#[derive(Deserialize)]
struct Id {
    id: String,
}
#[derive(Deserialize)]
struct Folders {
    folders: Vec<Folder>,
}
#[derive(Deserialize)]
struct PutFile {
    note: String,
    /// base64
    data: String,
}
/// A file dropped on the note (desktop): read here, the page only has its path. Only what `put_file` takes is kept (an
/// image or a PDF, 25 MB at most), so no other file can be read through it.
#[derive(Deserialize)]
struct PutPath {
    note: String,
    path: String,
}
#[derive(Deserialize)]
struct FileRef {
    note: String,
    file: String,
}
#[derive(Deserialize)]
struct Password {
    password: String,
    #[serde(default)]
    hint: String,
}
#[derive(Deserialize)]
struct Change {
    old: String,
    password: String,
    #[serde(default)]
    hint: String,
}
#[derive(Deserialize)]
struct LockNote {
    id: String,
    locked: bool,
}

pub fn register(r: &mut dw_core::Registry) {
    r.method("notes.list", |_: Value| async { Ok(tokio::task::spawn_blocking(|| list(&folder())).await?) });
    r.method("notes.get", |a: Id| async move { tokio::task::spawn_blocking(move || get(&folder(), &a.id)).await? });
    r.method("notes.save", |n: Note| async move { tokio::task::spawn_blocking(move || save(&folder(), &n)).await? });
    r.method("notes.meta", |m: Meta| async move { tokio::task::spawn_blocking(move || meta(&folder(), &m)).await? });
    r.method("notes.delete", |a: Id| async move { tokio::task::spawn_blocking(move || delete(&folder(), &a.id)).await? });
    r.method("notes.trash.empty", |_: Value| async { tokio::task::spawn_blocking(|| empty_trash(&folder())).await? });
    r.method("notes.folders", |_: Value| async { Ok(tokio::task::spawn_blocking(|| read_folders(&folder())).await?) });
    r.method("notes.folders.save", |a: Folders| async move { tokio::task::spawn_blocking(move || save_folders(&folder(), &a.folders)).await? });
    r.method("notes.folders.delete", |a: Id| async move { tokio::task::spawn_blocking(move || delete_folder(&folder(), &a.id)).await? });
    r.method("notes.file.put", |a: PutFile| async move {
        tokio::task::spawn_blocking(move || {
            use base64::Engine;
            let bytes = base64::engine::general_purpose::STANDARD.decode(a.data.as_bytes())?;
            put_file(&folder(), &a.note, &bytes)
        })
        .await?
    });
    r.method("notes.file.put_path", |a: PutPath| async move {
        tokio::task::spawn_blocking(move || {
            let p = Path::new(&a.path);
            anyhow::ensure!(std::fs::metadata(p)?.len() <= FILE_MAX as u64, "file too large (25 MB at most)");
            put_file(&folder(), &a.note, &std::fs::read(p)?)
        })
        .await?
    });
    r.method("notes.file.get", |a: FileRef| async move {
        tokio::task::spawn_blocking(move || {
            use base64::Engine;
            Ok(base64::engine::general_purpose::STANDARD.encode(read_file(&folder(), &a.note, &a.file)?.as_slice()))
        })
        .await?
    });
    r.method("notes.file.path", |a: FileRef| async move {
        tokio::task::spawn_blocking(move || Ok(viewer_path(&folder(), &a.note, &a.file)?.to_string_lossy().into_owned())).await?
    });
    // locked notes (notes/lock.rs): Argon2id takes a moment, off the async threads
    r.method("notes.lock.status", |_: Value| async { Ok(lock::status(&folder())) });
    r.method("notes.lock.setup", |a: Password| async move { tokio::task::spawn_blocking(move || lock::setup(&folder(), a.password, &a.hint)).await? });
    r.method("notes.lock.unlock", |a: Password| async move { tokio::task::spawn_blocking(move || lock::unlock(&folder(), a.password)).await? });
    r.method("notes.lock.lock", |_: Value| async {
        lock::lock_now(&folder());
        Ok(())
    });
    r.method("notes.lock.change", |a: Change| async move { tokio::task::spawn_blocking(move || lock::change(&folder(), a.old, a.password, &a.hint)).await? });
    r.method("notes.lock.touch", |_: Value| async {
        lock::touch(&folder());
        Ok(())
    });
    r.method("notes.lock.note", |a: LockNote| async move { tokio::task::spawn_blocking(move || set_locked(&folder(), &a.id, a.locked)).await? });
    // 15 minutes without use lock the notes again; quitting locks them (the keys are wiped from memory)
    r.on_start(|| {
        tokio::spawn(async {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                lock::expire();
            }
        });
    });
    r.on_quit(lock::lock_all);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("dw-notes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn saves_lists_reads_deletes() {
        let d = tmp("cycle");
        assert!(list(&d).is_empty());
        let a = Note { id: "a1".into(), title: "First".into(), created: 1, updated: 1, blocks: vec![serde_json::json!({"type": "text", "text": "hi"})], ..Default::default() };
        let b = Note { id: "b2".into(), title: "Second".into(), created: 2, updated: 5, ..Default::default() };
        save(&d, &a).unwrap();
        save(&d, &b).unwrap();
        let l = list(&d);
        assert_eq!(l.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["b2", "a1"]);
        let got = get(&d, "a1").unwrap().unwrap();
        assert_eq!(got.title, "First");
        assert_eq!(got.blocks[0]["text"], "hi");
        delete(&d, "a1").unwrap();
        assert!(get(&d, "a1").unwrap().is_none());
        delete(&d, "a1").unwrap(); // already gone: fine
        assert_eq!(list(&d).len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn refuses_ids_outside_the_folder() {
        let d = tmp("ids");
        for id in ["../x", "a/b", "", "a.b", "..", &"x".repeat(65)] {
            assert!(save(&d, &Note { id: id.to_string(), ..Default::default() }).is_err(), "{id}");
            assert!(get(&d, id).is_err(), "{id}");
            assert!(delete(&d, id).is_err(), "{id}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn skips_unreadable_files() {
        let d = tmp("bad");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("broken.json"), b"{not json").unwrap();
        std::fs::write(d.join("other.txt"), b"x").unwrap();
        save(&d, &Note { id: "ok".into(), created: 3, ..Default::default() }).unwrap();
        assert_eq!(list(&d).len(), 1);
        assert!(std::fs::read(d.join("broken.json")).is_ok()); // left as it was
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn save_keeps_the_metadata_on_disk() {
        let d = tmp("meta");
        let n = Note { id: "n1".into(), title: "T".into(), blocks: vec![serde_json::json!({"type": "text", "text": "one"}), serde_json::json!({"type": "draw"}), serde_json::json!({"type": "text", "text": "two"})], ..Default::default() };
        save(&d, &n).unwrap();
        save_folders(&d, &[Folder { id: "f1".into(), name: " Ideas ".into(), parent: String::new() }]).unwrap();
        meta(&d, &Meta { id: "n1".into(), pinned: Some(true), folder: Some("f1".into()), ..Default::default() }).unwrap();
        // the editor's copy, older: its title is kept, not its metadata
        save(&d, &Note { title: "T2".into(), ..n.clone() }).unwrap();
        let g = get(&d, "n1").unwrap().unwrap();
        assert!(g.pinned);
        assert_eq!(g.folder, "f1");
        assert_eq!(g.title, "T2");
        let e = &list(&d)[0];
        assert_eq!(e.text, "one\ntwo");
        assert!(meta(&d, &Meta { id: "n1".into(), folder: Some("nope".into()), ..Default::default() }).is_err());
        assert_eq!(read_folders(&d)[0].name, "Ideas");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn trash_restores_purges_and_empties() {
        let d = tmp("trash");
        save_folders(&d, &[Folder { id: "f1".into(), name: "A".into(), parent: String::new() }, Folder { id: "f2".into(), name: "B".into(), parent: "f1".into() }]).unwrap();
        for id in ["a", "b", "c"] {
            save(&d, &Note { id: id.into(), ..Default::default() }).unwrap();
        }
        meta(&d, &Meta { id: "a".into(), folder: Some("f2".into()), ..Default::default() }).unwrap();
        // deleting f1 takes f2 with it, and a goes to the trash
        assert_eq!(delete_folder(&d, "f1").unwrap(), 1);
        assert!(read_folders(&d).is_empty());
        let a = get(&d, "a").unwrap().unwrap();
        assert!(a.deleted > 0);
        // restored: its folder is gone, it goes to the top
        meta(&d, &Meta { id: "a".into(), deleted: Some(false), ..Default::default() }).unwrap();
        let a = get(&d, "a").unwrap().unwrap();
        assert_eq!((a.deleted, a.folder.as_str()), (0, ""));
        // b deleted 31 days ago: the list takes it away for good
        meta(&d, &Meta { id: "b".into(), deleted: Some(true), ..Default::default() }).unwrap();
        let l = list_at(&d, now_ms() + TRASH_MS + 86_400_000);
        assert!(!l.iter().any(|e| e.id == "b"));
        assert!(get(&d, "b").unwrap().is_none());
        meta(&d, &Meta { id: "c".into(), deleted: Some(true), ..Default::default() }).unwrap();
        assert_eq!(empty_trash(&d).unwrap(), 1);
        assert_eq!(list(&d).iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["a"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn refuses_bad_folders() {
        let d = tmp("folders");
        let f = |id: &str, parent: &str| Folder { id: id.into(), name: "x".into(), parent: parent.into() };
        assert!(save_folders(&d, &[f("a", "a")]).is_err());
        assert!(save_folders(&d, &[f("a", "b"), f("b", "a")]).is_err());
        assert!(save_folders(&d, &[f("a", "zz")]).is_err());
        assert!(save_folders(&d, &[f("a", ""), f("a", "")]).is_err());
        assert!(save_folders(&d, &[f("../x", "")]).is_err());
        assert!(save_folders(&d, &[Folder { name: "  ".into(), ..f("a", "") }]).is_err());
        assert!(save_folders(&d, &[f("a", ""), f("b", "a")]).is_ok());
        // the folders' file is never taken for a note
        assert!(list(&d).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn attached_files() {
        let d = tmp("files");
        let png = [b"\x89PNG\r\n\x1a\n".as_slice(), b"rest"].concat();
        let a = put_file(&d, "n1", &png).unwrap();
        assert_eq!(a.mime, "image/png");
        assert!(a.file.ends_with(".png") && valid_file(&a.file));
        assert_eq!(put_file(&d, "n1", &png).unwrap(), a); // the same file once
        assert!(put_file(&d, "n1", b"MZ\x90\x00 an exe").is_err());
        assert!(put_file(&d, "../x", &png).is_err());
        assert!(file_path(&d, "n1", "../../x.png").is_err());
        assert!(file_path(&d, "n1", &a.file).is_ok());
        let pdf = put_file(&d, "n1", b"%PDF-1.7 ...").unwrap();
        // a block uses the png only: the pdf goes (age 0 here)
        let n = Note { id: "n1".into(), blocks: vec![serde_json::json!({"type": "file", "file": a.file})], ..Default::default() };
        save(&d, &n).unwrap();
        unused_files(&d, &n, std::time::Duration::ZERO);
        assert!(file_path(&d, "n1", &pdf.file).is_err());
        assert!(file_path(&d, "n1", &a.file).is_ok());
        // the table's text is searched
        let t = Note { id: "t".into(), blocks: vec![serde_json::json!({"type": "table", "rows": [[{"text": "EUR"}, {"text": "1.08"}]]})], ..Default::default() };
        save(&d, &t).unwrap();
        assert!(list(&d).iter().any(|e| e.text == "EUR | 1.08"));
        // deleted for good: its files go with it
        delete(&d, "n1").unwrap();
        assert!(!d.join("files").join("n1").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Whether the bytes hold the text anywhere.
    fn holds(b: &[u8], text: &str) -> bool {
        b.windows(text.len()).any(|w| w == text.as_bytes())
    }

    #[test]
    fn locked_notes_are_sealed_on_disk() {
        let d = tmp("locked");
        let png = [b"\x89PNG\r\n\x1a\n".as_slice(), b"PICTURE-SECRET"].concat();
        let n = Note { id: "s1".into(), title: "Bank".into(), created: 1, updated: 1, blocks: vec![serde_json::json!({"type": "text", "text": "PIN 4321 #private"})], ..Default::default() };
        save(&d, &n).unwrap();
        let f = put_file(&d, "s1", &png).unwrap();
        // no password yet: nothing can be locked
        assert!(set_locked(&d, "s1", true).is_err());
        lock::setup(&d, "pw".into(), "").unwrap();
        set_locked(&d, "s1", true).unwrap();
        let on_disk = std::fs::read(d.join("s1.json")).unwrap();
        assert!(!holds(&on_disk, "4321") && holds(&on_disk, "Bank"));
        let stored = std::fs::read(d.join("files").join("s1").join(&f.file)).unwrap();
        assert!(lock::is_sealed_file(&stored) && !holds(&stored, "PICTURE-SECRET"));
        // the list: its title and the lock, no text
        let e = list(&d).into_iter().find(|e| e.id == "s1").unwrap();
        assert!(e.locked && e.text.is_empty() && e.title == "Bank");
        // unlocked: its blocks and its file, never a path for the system's viewer
        assert_eq!(get(&d, "s1").unwrap().unwrap().blocks[0]["text"], "PIN 4321 #private");
        assert_eq!(read_file(&d, "s1", &f.file).unwrap().as_slice(), png.as_slice());
        assert!(viewer_path(&d, "s1", &f.file).is_err());
        // a save while unlocked stays sealed, and so does a new file
        save(&d, &Note { blocks: vec![serde_json::json!({"type": "text", "text": "PIN 9876"})], ..n.clone() }).unwrap();
        let on_disk = std::fs::read(d.join("s1.json")).unwrap();
        assert!(!holds(&on_disk, "9876"));
        let gif = put_file(&d, "s1", b"GIF89a GIF-SECRET").unwrap();
        assert!(!holds(&std::fs::read(d.join("files").join("s1").join(&gif.file)).unwrap(), "GIF-SECRET"));
        // pin, move to the trash and back: still sealed
        meta(&d, &Meta { id: "s1".into(), pinned: Some(true), deleted: Some(true), ..Default::default() }).unwrap();
        meta(&d, &Meta { id: "s1".into(), deleted: Some(false), ..Default::default() }).unwrap();
        assert!(!holds(&std::fs::read(d.join("s1.json")).unwrap(), "9876"));
        // locked: no blocks, no file, no save, no new file
        lock::lock_now(&d);
        let g = get(&d, "s1").unwrap().unwrap();
        assert!(g.locked && g.closed && g.blocks.is_empty() && g.sealed.is_empty() && g.pinned);
        assert!(!serde_json::to_string(&g).unwrap().contains("9876"));
        assert!(read_file(&d, "s1", &f.file).is_err());
        assert!(save(&d, &Note { blocks: vec![], ..n.clone() }).is_err());
        assert!(put_file(&d, "s1", b"GIF89a other").is_err());
        assert!(set_locked(&d, "s1", false).is_err());
        assert!(!holds(&std::fs::read(d.join("s1.json")).unwrap(), "9876"));
        // the lock removed: all in the clear again
        assert!(lock::unlock(&d, "pw".into()).unwrap());
        let g = get(&d, "s1").unwrap().unwrap();
        assert_eq!((g.blocks[0]["text"].as_str(), g.closed), (Some("PIN 9876"), false));
        set_locked(&d, "s1", false).unwrap();
        assert!(holds(&std::fs::read(d.join("s1.json")).unwrap(), "9876"));
        assert!(holds(&std::fs::read(d.join("files").join("s1").join(&f.file)).unwrap(), "PICTURE-SECRET"));
        assert!(viewer_path(&d, "s1", &f.file).is_ok());
        assert!(!list(&d)[0].locked);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_new_password_encrypts_again() {
        let d = tmp("rekey");
        save(&d, &Note { id: "k1".into(), blocks: vec![serde_json::json!({"type": "text", "text": "alpha"})], ..Default::default() }).unwrap();
        let f = put_file(&d, "k1", b"%PDF-1.7 PDF-SECRET").unwrap();
        lock::setup(&d, "one".into(), "").unwrap();
        set_locked(&d, "k1", true).unwrap();
        let before = read(&d.join("k1.json")).unwrap().key;
        assert!(!lock::change(&d, "wrong".into(), "two".into(), "").unwrap());
        assert!(lock::change(&d, "one".into(), "two".into(), "hint").unwrap());
        let after = read(&d.join("k1.json")).unwrap();
        assert_ne!(after.key, before);
        let stored = std::fs::read(d.join("files").join("k1").join(&f.file)).unwrap();
        assert_eq!(lock::file_key(&stored).unwrap(), after.key);
        let lf: serde_json::Value = serde_json::from_slice(&std::fs::read(d.join("lock.json")).unwrap()).unwrap();
        assert_eq!(lf["keys"].as_array().unwrap().len(), 1); // the old key is gone
        lock::lock_now(&d);
        assert!(!lock::unlock(&d, "one".into()).unwrap());
        assert!(lock::unlock(&d, "two".into()).unwrap());
        assert_eq!(get(&d, "k1").unwrap().unwrap().blocks[0]["text"], "alpha");
        assert!(holds(&read_file(&d, "k1", &f.file).unwrap(), "PDF-SECRET"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_unlock_tidies_what_a_crash_left() {
        let d = tmp("tidy");
        save(&d, &Note { id: "c1".into(), ..Default::default() }).unwrap();
        lock::setup(&d, "pw".into(), "").unwrap();
        set_locked(&d, "c1", true).unwrap();
        // a file of the locked note left in the clear (written by hand here)
        let fd = d.join("files").join("c1");
        std::fs::create_dir_all(&fd).unwrap();
        std::fs::write(fd.join("0123456789abcdef.png"), b"\x89PNG\r\n\x1a\nCLEAR").unwrap();
        lock::lock_now(&d);
        assert!(lock::unlock(&d, "pw".into()).unwrap());
        let b = std::fs::read(fd.join("0123456789abcdef.png")).unwrap();
        assert!(lock::is_sealed_file(&b) && !holds(&b, "CLEAR"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
