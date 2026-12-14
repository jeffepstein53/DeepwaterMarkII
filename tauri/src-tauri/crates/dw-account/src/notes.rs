//! The Notes tab's notes (ui/pages/notes): one file per note, `<data>/notes/<id>.json`, written atomically, owner only
//! on Unix (the user's own writing). The daily backup copies the folder with the rest of the data. A note is
//! {id, title, created, updated, blocks}; its blocks (text paragraphs, drawings) are the interface's: kept as they come.
//! RPC methods `notes.list`, `notes.get`, `notes.save`, `notes.delete` (ui/api/notes.ts).
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// A note's file may not grow past this (a drawing is a list of points: thousands of strokes stay far below).
const MAX_BYTES: usize = 16 << 20;

/// Writes one at a time (a save and a delete of the same note never cross).
static LOCK: Mutex<()> = Mutex::new(());

fn folder() -> PathBuf {
    dw_core::paths::data("notes")
}

/// An id the interface made: letters, digits, "-" and "_" only, so that it can only name a file of the folder.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn file(dir: &Path, id: &str) -> anyhow::Result<PathBuf> {
    anyhow::ensure!(valid_id(id), "bad note id");
    Ok(dir.join(format!("{id}.json")))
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
}

/// A note in the list: no blocks.
#[derive(Serialize)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub created: i64,
    pub updated: i64,
}

/// Every note of the folder, newest first (by creation: a note does not move up as it is written). A file that cannot
/// be read is left out, never touched.
pub fn list(dir: &Path) -> Vec<Entry> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut out: Vec<Entry> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let id = p.file_stem()?.to_str()?.to_string();
            if p.extension()? != "json" || !valid_id(&id) {
                return None;
            }
            let n: Note = serde_json::from_slice(&std::fs::read(&p).ok()?).ok()?;
            Some(Entry { id, title: n.title, created: n.created, updated: n.updated })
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
            Ok(Some(n))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn save(dir: &Path, n: &Note) -> anyhow::Result<()> {
    let p = file(dir, &n.id)?;
    let bytes = serde_json::to_vec(n)?;
    anyhow::ensure!(bytes.len() <= MAX_BYTES, "note too large");
    let _g = LOCK.lock();
    dw_core::paths::create_private_dir_all(dir)?;
    dw_core::paths::write_atomic_private(&p, &bytes)?;
    Ok(())
}

pub fn delete(dir: &Path, id: &str) -> anyhow::Result<()> {
    let p = file(dir, id)?;
    let _g = LOCK.lock();
    match std::fs::remove_file(p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

pub fn register(r: &mut dw_core::Registry) {
    r.method("notes.list", |_: Value| async { Ok(tokio::task::spawn_blocking(|| list(&folder())).await?) });
    r.method("notes.get", |a: Id| async move { tokio::task::spawn_blocking(move || get(&folder(), &a.id)).await? });
    r.method("notes.save", |n: Note| async move { tokio::task::spawn_blocking(move || save(&folder(), &n)).await? });
    r.method("notes.delete", |a: Id| async move { tokio::task::spawn_blocking(move || delete(&folder(), &a.id)).await? });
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
        let a = Note { id: "a1".into(), title: "First".into(), created: 1, updated: 1, blocks: vec![serde_json::json!({"type": "text", "text": "hi"})] };
        let b = Note { id: "b2".into(), title: "Second".into(), created: 2, updated: 5, blocks: vec![] };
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
}
