//! Retention for the undo and Local History stores. Without it both grow for
//! as long as Vix is used, and keep the text of files long deleted.
//!
//! [`sweep`] removes what is older than [`Limits`] allows, then the oldest
//! until the two stores together fit its size. A labelled snapshot is a
//! milestone the person named: it is counted but never removed. Only files
//! the stores write themselves are touched, and no link is followed.
//!
//! Owning spec: `crates/vix-undo-store/spec/index.md`.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// What the two stores may keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The oldest entry kept, or no limit of age.
    max_age: Option<Duration>,
    /// The most the two stores hold together, or no limit of size.
    max_bytes: Option<u64>,
}

impl Limits {
    /// Keep entries at most `days` old, and `megabytes` in all; `0` sets no
    /// limit of that kind.
    #[must_use]
    pub fn new(days: u32, megabytes: u32) -> Self {
        Self {
            max_age: (days > 0)
                .then(|| Duration::from_secs(u64::from(days).saturating_mul(24 * 60 * 60))),
            max_bytes: (megabytes > 0).then(|| u64::from(megabytes).saturating_mul(1024 * 1024)),
        }
    }
}

/// What a sweep removed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Swept {
    /// Saved undo histories and snapshots removed.
    pub entries: u64,
    /// Their size in bytes.
    pub bytes: u64,
}

/// One saved undo history or snapshot.
struct Entry {
    /// The file.
    path: PathBuf,
    /// When it was written.
    time: SystemTime,
    /// Its size.
    bytes: u64,
    /// A labelled snapshot: never removed.
    keep: bool,
}

/// Where the two stores live by default: `(<config>/undo, <config>/history)`.
#[must_use]
pub fn default_roots() -> Option<(PathBuf, PathBuf)> {
    let config = vix_settings::Settings::config_path()?;
    let dir = config.parent()?;
    Some((dir.join("undo"), dir.join("history")))
}

/// Whether `name` is the hash the stores name their files and folders by.
fn is_hash(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The plain files of `dir`, with their names; links and folders are left out.
fn files(dir: &Path) -> impl Iterator<Item = (String, PathBuf, std::fs::Metadata)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let meta = e.metadata().ok()?;
            Some((name, e.path(), meta))
        })
}

/// The saved undo histories under `root`.
fn undo_entries(root: &Path, out: &mut Vec<Entry>) {
    for (name, path, meta) in files(root) {
        if !name.strip_suffix(".json").is_some_and(is_hash) {
            continue;
        }
        let Ok(time) = meta.modified() else { continue };
        out.push(Entry {
            path,
            time,
            bytes: meta.len(),
            keep: false,
        });
    }
}

/// The snapshots under `root`. A snapshot's name is when it was taken.
fn snapshot_entries(root: &Path, out: &mut Vec<Entry>) {
    let dirs = std::fs::read_dir(root).into_iter().flatten().flatten();
    for dir in dirs {
        if !dir.file_type().is_ok_and(|t| t.is_dir())
            || !dir.file_name().to_str().is_some_and(is_hash)
        {
            continue;
        }
        for (name, path, meta) in files(&dir.path()) {
            let Some(id) = name
                .strip_suffix(".snap")
                .and_then(|stem| stem.parse::<u64>().ok())
            else {
                continue;
            };
            let Some(time) = UNIX_EPOCH.checked_add(Duration::from_millis(id)) else {
                continue;
            };
            let keep = path.with_extension("label").exists();
            out.push(Entry {
                path,
                time,
                bytes: meta.len(),
                keep,
            });
        }
    }
}

/// Remove from the undo store at `undo` and the Local History store at
/// `history` what `limits` no longer allows at `now`. A file that cannot be
/// removed is left, and not counted.
#[must_use]
pub fn sweep(undo: &Path, history: &Path, limits: Limits, now: SystemTime) -> Swept {
    let mut entries = Vec::new();
    undo_entries(undo, &mut entries);
    snapshot_entries(history, &mut entries);
    entries.sort_by_key(|e| e.time);
    let mut total = entries.iter().fold(0_u64, |n, e| n.saturating_add(e.bytes));
    let mut swept = Swept::default();
    for entry in entries.iter().filter(|e| !e.keep) {
        let expired = limits
            .max_age
            .is_some_and(|max| now.duration_since(entry.time).is_ok_and(|age| age > max));
        let over = limits.max_bytes.is_some_and(|max| total > max);
        if !(expired || over) || std::fs::remove_file(&entry.path).is_err() {
            continue;
        }
        total = total.saturating_sub(entry.bytes);
        swept.entries = swept.entries.saturating_add(1);
        swept.bytes = swept.bytes.saturating_add(entry.bytes);
        // A file's folder goes with its last snapshot; a folder that still
        // holds something stays, and so does the undo store's own.
        if let Some(parent) = entry.path.parent()
            && parent != undo
        {
            let _ = std::fs::remove_dir(parent);
        }
    }
    swept
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Write `bytes` bytes at `path`, last changed `days` days ago.
    fn aged(path: &Path, bytes: usize, days: u64) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![b'x'; bytes]).unwrap();
        let when = SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(when)
            .unwrap();
    }

    /// The path of a snapshot of file `n`, taken `days` days ago.
    fn snap(history: &Path, n: u8, days: u64) -> PathBuf {
        let when = SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60);
        let ms = when.duration_since(UNIX_EPOCH).unwrap().as_millis();
        history.join(format!("{n:064}")).join(format!("{ms}.snap"))
    }

    fn roots(tag: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("vix_retention_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("undo")).unwrap();
        (dir.join("undo"), dir.join("history"))
    }

    #[test]
    fn old_entries_go_and_new_and_labelled_ones_stay() {
        let (undo, history) = roots("age");
        let old_undo = undo.join(format!("{:064}.json", 1));
        let new_undo = undo.join(format!("{:064}.json", 2));
        let stray = undo.join("notes.txt");
        aged(&old_undo, 10, 40);
        aged(&new_undo, 10, 1);
        aged(&stray, 10, 400);
        let old = snap(&history, 3, 40);
        let new = snap(&history, 4, 1);
        let named = snap(&history, 5, 400);
        for s in [&old, &new, &named] {
            aged(s, 10, 0);
        }
        std::fs::write(named.with_extension("label"), "release").unwrap();

        let swept = sweep(&undo, &history, Limits::new(30, 0), SystemTime::now());
        assert_eq!(
            swept,
            Swept {
                entries: 2,
                bytes: 20
            }
        );
        assert!(!old_undo.exists() && !old.exists());
        assert!(!old.parent().unwrap().exists(), "the emptied folder goes");
        assert!(new_undo.exists() && new.exists() && named.exists() && stray.exists());
    }

    #[test]
    fn over_the_size_limit_the_oldest_go_first() {
        let (undo, history) = roots("size");
        let oldest = undo.join(format!("{:064}.json", 1));
        let newest = undo.join(format!("{:064}.json", 2));
        aged(&oldest, 700 * 1024, 3);
        aged(&newest, 700 * 1024, 1);
        let swept = sweep(&undo, &history, Limits::new(0, 1), SystemTime::now());
        assert_eq!(swept.entries, 1);
        assert!(!oldest.exists() && newest.exists());
        assert!(undo.exists());
    }

    #[test]
    fn no_limits_remove_nothing() {
        let (undo, history) = roots("none");
        let old = undo.join(format!("{:064}.json", 1));
        aged(&old, 10, 4000);
        let swept = sweep(&undo, &history, Limits::new(0, 0), SystemTime::now());
        assert_eq!(swept, Swept::default());
        assert!(old.exists());
    }
}
