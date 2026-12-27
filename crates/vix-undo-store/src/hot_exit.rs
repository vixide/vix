//! Hot exit: backups of unsaved buffers, so a crash or a forced quit never
//! loses typed text (T629).
//!
//! A [`BackupStore`] is a directory (`<config>/backup/` for a real run) of
//! small JSON files, one per dirty buffer:
//!
//! - a buffer with a file is named by the hash of its *identity* — the
//!   canonical local path, or the `ssh://host/path` form of a remote one, so
//!   two hosts' `/etc/hosts` never share a backup — exactly the path-hash
//!   naming the persistent undo store uses;
//! - an untitled buffer is named `untitled-<workspace hash>-<session id>`,
//!   its stable session id ([`new_session_id`]) kept on the tab, so the next
//!   backup of the same buffer replaces its file and a workspace only offers
//!   back its own untitled buffers.
//!
//! Each file holds the identity, the text, and the text's SHA-256 (the same
//! content hash the undo store tags histories with); [`BackupStore::read`]
//! rejects a file whose hash does not match, so a torn or hand-edited backup
//! is never offered. Nothing here applies a backup: the host only ever
//! offers it, shown as a diff against the file.
//!
//! A backup also records its [`Origin`] (T1122): the running editor that
//! wrote it, which holds a lock ([`BackupStore::claim`]) a second editor can
//! test ([`BackupStore::is_running`]), and the version of the file the text
//! was read from.
//!
//! Owning spec: `crates/vix-undo-store/spec/index.md`.

use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use sha2::{Digest as _, Sha256};

use crate::sha;

/// [`sha`] of the text the pieces join to, without joining them.
fn sha_chunks<'t>(chunks: impl Iterator<Item = &'t str>) -> String {
    use std::fmt::Write as _;
    let mut h = Sha256::new();
    for chunk in chunks {
        h.update(chunk.as_bytes());
    }
    h.finalize().iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// Prefix of an untitled buffer's backup file name.
const UNTITLED_PREFIX: &str = "untitled-";

/// Which buffer a backup belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupKey<'a> {
    /// A buffer with a file: its identity (see [`local_identity`]).
    File(&'a str),
    /// An untitled buffer of `workspace`, by its session id.
    Untitled {
        /// The workspace's session key.
        workspace: &'a str,
        /// The buffer's session id ([`new_session_id`]).
        id: &'a str,
    },
}

/// A backup read back from the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    /// The identity it was written under (a path, or `untitled:<id>`).
    pub identity: String,
    /// The unsaved text.
    pub text: String,
}

/// The version of a file that a buffer's text was read from: its length and
/// modification time (T1122).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct BaseVersion {
    /// Size in bytes.
    pub len: u64,
    /// Last modification time, when the platform reports one.
    pub modified: Option<SystemTime>,
}

impl BaseVersion {
    /// The version with this length and modification time.
    #[must_use]
    pub fn new(len: u64, modified: Option<SystemTime>) -> Self {
        Self { len, modified }
    }
}

/// What a backup records about where its text came from (T1122). A backup
/// written before these were recorded has neither.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Origin {
    /// The [`Owner::id`] of the editor that wrote it.
    pub owner: Option<String>,
    /// The file version the unsaved edits are based on.
    pub base: Option<BaseVersion>,
}

/// One running editor's claim on the backups it writes: a locked file the
/// operating system releases when the process ends, however it ends.
/// Dropping it gives the claim up.
#[derive(Debug)]
pub struct Owner {
    /// Unique across processes; recorded in each backup.
    id: String,
    /// The locked file and its path; `None` where locking is not possible,
    /// and then no other editor takes this one to be running.
    lock: Option<(File, PathBuf)>,
}

impl Owner {
    /// The id recorded in this owner's backups.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        if let Some((file, path)) = self.lock.take() {
            drop(file);
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Create, lock and publish the lock file for `id` in `dir`. It is locked
/// before it takes its final name, so no one sees it unlocked while its
/// owner lives.
fn lock_file(dir: &Path, id: &str) -> io::Result<(File, PathBuf)> {
    std::fs::create_dir_all(dir)?;
    let temp = dir.join(format!("{id}.new"));
    let file = File::create(&temp)?;
    let path = dir.join(format!("{id}.lock"));
    let locked = file
        .try_lock()
        .map_err(io::Error::from)
        .and_then(|()| std::fs::rename(&temp, &path));
    if let Err(e) = locked {
        let _ = std::fs::remove_file(&temp);
        return Err(e);
    }
    Ok((file, path))
}

/// How much of a backup file [`BackupStore::origin_of`] reads: everything
/// before the text is far shorter, whatever the identity.
const HEADER_LIMIT: u64 = 64 * 1024;

/// What precedes the text in a backup file. It cannot occur inside a JSON
/// string, where every quote is escaped.
const TEXT_FIELD: &[u8] = b",\"text\":\"";

/// The fields before the text.
#[derive(serde::Deserialize)]
struct Header {
    /// See [`Origin::owner`].
    #[serde(default)]
    owner: Option<String>,
    /// [`BaseVersion::len`].
    #[serde(default)]
    base_len: Option<u64>,
    /// [`BaseVersion::modified`], in nanoseconds since the Unix epoch.
    #[serde(default)]
    base_ns: Option<u64>,
}

impl Header {
    /// The origin these fields record.
    fn origin(self) -> Origin {
        Origin {
            owner: self.owner,
            base: self.base_len.map(|len| {
                BaseVersion::new(
                    len,
                    self.base_ns.and_then(|ns| {
                        SystemTime::UNIX_EPOCH.checked_add(Duration::from_nanos(ns))
                    }),
                )
            }),
        }
    }
}

/// The JSON object's opening, up to the text's opening quote.
fn head(identity: &str, hash: &str, origin: &Origin) -> io::Result<String> {
    use std::fmt::Write as _;
    let quoted = |s: &str| serde_json::to_string(s).map_err(io::Error::other);
    let mut head = format!(
        "{{\"identity\":{},\"hash\":{}",
        quoted(identity)?,
        quoted(hash)?
    );
    if let Some(owner) = &origin.owner {
        let _ = write!(head, ",\"owner\":{}", quoted(owner)?);
    }
    if let Some(base) = origin.base {
        let _ = write!(head, ",\"base_len\":{}", base.len);
        let ns = base
            .modified
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .and_then(|d| u64::try_from(d.as_nanos()).ok());
        if let Some(ns) = ns {
            let _ = write!(head, ",\"base_ns\":{ns}");
        }
    }
    head.push_str(",\"text\":\"");
    Ok(head)
}

/// The file's JSON shape, borrowed: what [`BackupStore::write_chunks`]
/// writes by hand, kept so a test checks the two agree byte for byte.
#[cfg(test)]
#[derive(serde::Serialize)]
struct StoredRef<'a> {
    /// Which buffer this backup is for (path, `ssh://` form, or `untitled:<id>`).
    identity: &'a str,
    /// SHA-256 of `text`, verified on read to reject torn/edited files.
    hash: &'a str,
    /// The unsaved buffer text.
    text: &'a str,
}

/// Owned form read from disk.
#[derive(serde::Deserialize)]
struct Stored {
    /// See [`StoredRef::identity`].
    identity: String,
    /// See [`StoredRef::hash`].
    hash: String,
    /// See [`StoredRef::text`].
    text: String,
}

/// The identity of a local file: its canonical path (the path as given when
/// it cannot be canonicalized), the same key the undo store hashes.
#[must_use]
pub fn local_identity(file: &Path) -> String {
    let canon = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    canon.to_string_lossy().into_owned()
}

/// A fresh session id for an untitled buffer: unique within this process
/// and, through the clock and the process id, across runs. Only ASCII
/// alphanumerics, so it is safe in a file name.
#[must_use]
pub fn new_session_id() -> String {
    // Distinguishes ids minted in the same millisecond by this process; the
    // clock and pid separate runs and concurrent editor instances.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    format!("{ms:x}p{:x}n{n:x}", std::process::id())
}

/// Whether `id` could have come from [`new_session_id`]. Guards
/// [`BackupStore::untitled_ids`] against stray or hostile file names in the
/// directory leaking into a path.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric())
}

/// The first 16 hex digits of the workspace's hash (enough to keep
/// workspaces apart in one directory).
fn workspace_tag(workspace: &str) -> String {
    sha(workspace).chars().take(16).collect()
}

/// A hot-exit backup store rooted at a directory.
#[derive(Debug, Clone)]
pub struct BackupStore {
    /// Directory holding the backup JSON files (created on first write).
    root: PathBuf,
}

impl BackupStore {
    /// A store rooted at `root` (tests use a temp directory).
    #[must_use]
    pub fn at(root: PathBuf) -> Self {
        Self { root }
    }

    /// The store under the user's config directory (`<config>/backup/`), or
    /// `None` when there is no config directory.
    #[must_use]
    pub fn default_location() -> Option<Self> {
        let dir = vix_settings::Settings::config_path()?
            .parent()?
            .join("backup");
        Some(Self::at(dir))
    }

    /// The directory this store keeps its backups in.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The backup file for `key`.
    #[must_use]
    pub fn path_of(&self, key: BackupKey<'_>) -> PathBuf {
        let name = match key {
            BackupKey::File(identity) => format!("{}.json", sha(identity)),
            BackupKey::Untitled { workspace, id } => {
                format!("{UNTITLED_PREFIX}{}-{id}.json", workspace_tag(workspace))
            }
        };
        self.root.join(name)
    }

    /// Whether a backup exists for `key` (a stat, no read).
    #[must_use]
    pub fn exists(&self, key: BackupKey<'_>) -> bool {
        self.path_of(key).is_file()
    }

    /// Write `text` as the backup for `key`, replacing any earlier one. The
    /// write is atomic and a new file is owner-only (a backup is unsaved
    /// text, possibly secret).
    ///
    /// # Errors
    /// Any I/O error creating the directory or writing the file.
    pub fn write(&self, key: BackupKey<'_>, text: &str) -> io::Result<()> {
        self.write_chunks(key, std::iter::once(text), &AtomicBool::new(false))
    }

    /// [`BackupStore::write`] for text held in pieces, such as a rope's
    /// chunks, without joining them (T859: a worker thread streams a large
    /// buffer's backup from a rope snapshot). `chunks` is walked twice, once
    /// for the hash and once to write, so it is cloned. The file's bytes are
    /// exactly those [`BackupStore::write`] writes for the joined text, with
    /// the same atomic, owner-only write.
    ///
    /// `cancel` is checked before the write and between chunks: once it is
    /// set, the write stops, the earlier backup (if any) stays as it was,
    /// and the result is an `Interrupted` error. A newer backup of the same
    /// buffer cancels an older one still being written this way.
    ///
    /// # Errors
    /// `Interrupted` when cancelled; any I/O error creating the directory or
    /// writing the file.
    pub fn write_chunks<'t, I>(
        &self,
        key: BackupKey<'_>,
        chunks: I,
        cancel: &AtomicBool,
    ) -> io::Result<()>
    where
        I: Iterator<Item = &'t str> + Clone,
    {
        self.write_chunks_at(&self.path_of(key), key, chunks, cancel, &Origin::default())
    }

    /// [`BackupStore::write_chunks`] into `path`, one of this key's files
    /// ([`BackupStore::path_of`] or [`BackupStore::alternate_path_of`]),
    /// recording `origin`.
    ///
    /// # Errors
    /// As [`BackupStore::write_chunks`].
    pub fn write_chunks_at<'t, I>(
        &self,
        path: &Path,
        key: BackupKey<'_>,
        chunks: I,
        cancel: &AtomicBool,
        origin: &Origin,
    ) -> io::Result<()>
    where
        I: Iterator<Item = &'t str> + Clone,
    {
        let cancelled = || io::Error::new(io::ErrorKind::Interrupted, "backup superseded");
        if cancel.load(Ordering::Relaxed) {
            return Err(cancelled());
        }
        std::fs::create_dir_all(&self.root)?;
        let identity = match key {
            BackupKey::File(identity) => identity.to_owned(),
            BackupKey::Untitled { id, .. } => format!("untitled:{id}"),
        };
        let hash = sha_chunks(chunks.clone());
        // The same bytes as `serde_json::to_string` of the whole object: the
        // fields in order, then the text escaped one chunk at a time (JSON
        // escapes characters one by one, and a chunk never splits a
        // character, so the pieces join to the whole text's escaping).
        let head = head(&identity, &hash, origin)?;
        // Owned here: the fallback write may call the closure a second time.
        let source = chunks;
        vix_fileops::write_atomic_private_with(path, |w| {
            w.write_all(head.as_bytes())?;
            let mut escaped = Vec::new();
            for chunk in source.clone() {
                if cancel.load(Ordering::Relaxed) {
                    return Err(cancelled());
                }
                escaped.clear();
                serde_json::to_writer(&mut escaped, chunk).map_err(io::Error::other)?;
                // Drop the quotes `to_writer` puts around one string.
                let inner = escaped
                    .get(1..escaped.len().saturating_sub(1))
                    .unwrap_or_default();
                w.write_all(inner)?;
            }
            w.write_all(b"\"}")
        })
    }

    /// Read the backup for `key`: `None` when there is none, or when it is
    /// unreadable or its content hash does not match its text.
    #[must_use]
    pub fn read(&self, key: BackupKey<'_>) -> Option<Backup> {
        Self::read_file(&self.path_of(key))
    }

    /// [`BackupStore::read`] of one backup file, with the origin it records.
    #[must_use]
    pub fn read_at(&self, path: &Path) -> Option<(Backup, Origin)> {
        let backup = Self::read_file(path)?;
        Some((backup, self.origin_of(path)))
    }

    /// The origin recorded in the backup file at `path`, read from its
    /// opening bytes only; empty when there is no file or it records none.
    #[must_use]
    pub fn origin_of(&self, path: &Path) -> Origin {
        let header = || -> Option<Header> {
            let mut start = Vec::new();
            File::open(path)
                .ok()?
                .take(HEADER_LIMIT)
                .read_to_end(&mut start)
                .ok()?;
            let end = start
                .windows(TEXT_FIELD.len())
                .position(|w| w == TEXT_FIELD)?;
            start.truncate(end);
            start.push(b'}');
            serde_json::from_slice(&start).ok()
        };
        header().map_or_default(Header::origin)
    }

    /// A second file for `key`, for an owner that must leave the one at
    /// [`BackupStore::path_of`] to another running editor. An untitled
    /// buffer's id is its own, so it has only the one.
    #[must_use]
    pub fn alternate_path_of(&self, key: BackupKey<'_>, owner: &str) -> PathBuf {
        match key {
            BackupKey::File(identity) => self.root.join(format!("{}~{owner}.json", sha(identity))),
            BackupKey::Untitled { .. } => self.path_of(key),
        }
    }

    /// Every backup file there is for `key`: the usual one first, then the
    /// alternates.
    #[must_use]
    pub fn paths_for(&self, key: BackupKey<'_>) -> Vec<PathBuf> {
        let main = self.path_of(key);
        let mut paths: Vec<PathBuf> = Vec::new();
        if let BackupKey::File(identity) = key
            && let Ok(entries) = std::fs::read_dir(&self.root)
        {
            let prefix = format!("{}~", sha(identity));
            paths.extend(entries.filter_map(Result::ok).filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let owner = name.strip_prefix(&prefix)?.strip_suffix(".json")?;
                valid_id(owner).then(|| e.path())
            }));
            paths.sort();
        }
        if main.is_file() {
            paths.insert(0, main);
        }
        paths
    }

    /// Delete one backup file. Best-effort: a missing file is fine.
    pub fn remove_at(&self, path: &Path) {
        if path.parent() == Some(self.root.as_path()) {
            let _ = std::fs::remove_file(path);
        }
    }

    /// The directory of the owners' lock files, beside the backups.
    fn owners_dir(&self) -> PathBuf {
        let mut name = self.root.file_name().unwrap_or_default().to_os_string();
        name.push("-owners");
        self.root.with_file_name(name)
    }

    /// Claim an owner id for this editor, held until the [`Owner`] drops.
    /// Lock files left by editors that died are removed on the way.
    #[must_use]
    pub fn claim(&self) -> Owner {
        let dir = self.owners_dir();
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "lock")
                // A shared lock, so two editors sweeping or asking at once
                // never take each other for the owner.
                && File::open(&path).is_ok_and(|f| f.try_lock_shared().is_ok())
            {
                let _ = std::fs::remove_file(path);
            }
        }
        let id = new_session_id();
        let lock = lock_file(&dir, &id).ok();
        Owner { id, lock }
    }

    /// Whether the editor that claimed `owner` is still running.
    #[must_use]
    pub fn is_running(&self, owner: &str) -> bool {
        if !valid_id(owner) {
            return false;
        }
        let path = self.owners_dir().join(format!("{owner}.lock"));
        File::open(path)
            .is_ok_and(|f| matches!(f.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock)))
    }

    /// Read and verify one backup file.
    fn read_file(path: &Path) -> Option<Backup> {
        let json = std::fs::read_to_string(path).ok()?;
        let stored: Stored = serde_json::from_str(&json).ok()?;
        (stored.hash == sha(&stored.text)).then_some(Backup {
            identity: stored.identity,
            text: stored.text,
        })
    }

    /// Delete the backup for `key`. Best-effort: a missing file is fine.
    pub fn remove(&self, key: BackupKey<'_>) {
        let _ = std::fs::remove_file(self.path_of(key));
    }

    /// The session ids of `workspace`'s untitled backups, sorted (oldest
    /// first, since ids start with the creation time).
    #[must_use]
    pub fn untitled_ids(&self, workspace: &str) -> Vec<String> {
        let prefix = format!("{UNTITLED_PREFIX}{}-", workspace_tag(workspace));
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut ids: Vec<String> = entries
            .filter_map(Result::ok)
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let id = name.strip_prefix(&prefix)?.strip_suffix(".json")?;
                valid_id(id).then(|| id.to_owned())
            })
            .collect();
        ids.sort();
        ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(tag: &str) -> BackupStore {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-hot-exit-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        BackupStore::at(dir)
    }

    #[test]
    fn ids_are_alphanumeric_and_identities_canonical() {
        assert!(valid_id("abc1"));
        assert!(!valid_id(""));
        assert!(!valid_id("ab-c") && !valid_id("../x"));
        let dir = vix_fileops::user_dirs::temp_dir();
        assert_eq!(
            local_identity(&dir.join(".")),
            dir.canonicalize().unwrap().to_string_lossy()
        );
        assert!(BackupStore::default_location().is_some());
    }

    #[test]
    fn a_file_backup_round_trips_and_is_removed() {
        let s = store("file");
        let key = BackupKey::File("/w/a.txt");
        assert!(!s.exists(key));
        s.write(key, "hello\n").unwrap();
        assert!(s.exists(key));
        let b = s.read(key).unwrap();
        assert_eq!(b.text, "hello\n");
        assert_eq!(b.identity, "/w/a.txt");
        s.write(key, "again").unwrap();
        assert_eq!(s.read(key).unwrap().text, "again");
        s.remove(key);
        assert!(s.read(key).is_none());
        let _ = std::fs::remove_dir_all(s.root());
    }

    #[test]
    fn identities_with_the_same_path_on_different_hosts_differ() {
        let s = store("hosts");
        let local = s.path_of(BackupKey::File("/etc/hosts"));
        let remote = s.path_of(BackupKey::File("ssh://box/etc/hosts"));
        assert_ne!(local, remote);
    }

    /// T859: the streamed write is byte for byte the old one-copy encoding,
    /// for text that needs escaping and splits into many pieces.
    #[test]
    fn chunked_writes_match_the_serialized_form() {
        let store = store("chunks");
        let text = "quote \" back \\ tab \t nl \n ctl \u{1} é 日本 \u{7f} end";
        let identity = "/tmp/a \"b\".txt";
        let expected = serde_json::to_string(&StoredRef {
            identity,
            hash: &sha(text),
            text,
        })
        .unwrap();
        let pieces: Vec<&str> = text
            .char_indices()
            .map(|(i, c)| &text[i..i + c.len_utf8()])
            .collect();
        let key = BackupKey::File(identity);
        store
            .write_chunks(key, pieces.iter().copied(), &AtomicBool::new(false))
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(store.path_of(key)).unwrap(),
            expected
        );
        store.write(key, text).unwrap();
        assert_eq!(
            std::fs::read_to_string(store.path_of(key)).unwrap(),
            expected
        );
        assert_eq!(store.read(key).unwrap().text, text);
        assert_eq!(sha_chunks(pieces.iter().copied()), sha(text));
    }

    /// T859: a cancelled write leaves the earlier backup as it was.
    #[test]
    fn a_cancelled_chunked_write_keeps_the_earlier_backup() {
        let store = store("cancel");
        let key = BackupKey::File("/tmp/c.txt");
        store.write(key, "first").unwrap();
        let cancel = AtomicBool::new(false);
        let pieces = ["second", " and more"].into_iter().inspect(|_| {
            cancel.store(true, Ordering::Relaxed);
        });
        let err = store.write_chunks(key, pieces, &cancel).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert_eq!(store.read(key).unwrap().text, "first");
        let err = store
            .write_chunks(key, std::iter::once("third"), &cancel)
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted, "cancelled before");
        assert_eq!(store.read(key).unwrap().text, "first");
    }

    #[test]
    fn a_tampered_backup_is_rejected() {
        let s = store("tamper");
        let key = BackupKey::File("/w/b.txt");
        s.write(key, "real").unwrap();
        let path = s.path_of(key);
        let json = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, json.replace("real", "fake")).unwrap();
        assert!(s.read(key).is_none());
        let _ = std::fs::remove_dir_all(s.root());
    }

    #[test]
    fn untitled_backups_are_listed_per_workspace() {
        let s = store("untitled");
        let a = new_session_id();
        let b = new_session_id();
        assert_ne!(a, b);
        assert!(valid_id(&a));
        s.write(
            BackupKey::Untitled {
                workspace: "/w1",
                id: &a,
            },
            "one",
        )
        .unwrap();
        s.write(
            BackupKey::Untitled {
                workspace: "/w2",
                id: &b,
            },
            "two",
        )
        .unwrap();
        s.write(BackupKey::File("/w1/x"), "file").unwrap();
        assert_eq!(s.untitled_ids("/w1"), vec![a.clone()]);
        assert_eq!(s.untitled_ids("/w2"), vec![b]);
        let got = s
            .read(BackupKey::Untitled {
                workspace: "/w1",
                id: &a,
            })
            .unwrap();
        assert_eq!(got.text, "one");
        assert_eq!(s.untitled_ids("/none"), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(s.root());
    }

    /// T1122: the origin round trips, and only it need be read to know it.
    #[test]
    fn a_backup_records_its_origin() {
        let s = store("origin");
        let key = BackupKey::File("/w/a \",\"text\":\".txt");
        let modified = SystemTime::UNIX_EPOCH.checked_add(Duration::new(1_700_000_000, 123));
        let origin = Origin {
            owner: Some("abc1".to_string()),
            base: Some(BaseVersion::new(7, modified)),
        };
        s.write_chunks_at(
            &s.path_of(key),
            key,
            std::iter::once("body"),
            &AtomicBool::new(false),
            &origin,
        )
        .unwrap();
        assert_eq!(s.origin_of(&s.path_of(key)), origin);
        let (backup, read) = s.read_at(&s.path_of(key)).unwrap();
        assert_eq!((backup.text.as_str(), read), ("body", origin));
        // A backup with no origin, as an older Vix wrote it.
        s.write(key, "body").unwrap();
        assert_eq!(s.origin_of(&s.path_of(key)), Origin::default());
        assert_eq!(s.origin_of(&s.root().join("none.json")), Origin::default());
        let _ = std::fs::remove_dir_all(s.root());
    }

    /// T1122: an owner counts as running until it is dropped.
    #[test]
    fn an_owner_is_running_while_it_is_held() {
        let s = store("owners");
        let a = s.claim();
        let b = s.claim();
        assert_ne!(a.id(), b.id());
        assert!(s.is_running(a.id()) && s.is_running(b.id()));
        let gone = a.id().to_string();
        drop(a);
        assert!(!s.is_running(&gone));
        assert!(s.is_running(b.id()), "the other is unaffected");
        assert!(!s.is_running("../x") && !s.is_running("never1"));
        // A lock file left by a process that died is swept on the next claim.
        let stale = s.owners_dir().join("dead1.lock");
        std::fs::write(&stale, "").unwrap();
        assert!(!s.is_running("dead1"));
        let _c = s.claim();
        assert!(!stale.exists());
        let _ = std::fs::remove_dir_all(s.owners_dir());
    }

    #[test]
    fn a_key_lists_its_usual_and_alternate_files() {
        let s = store("alternate");
        let key = BackupKey::File("/w/c.txt");
        let other = s.alternate_path_of(key, "abc1");
        assert_ne!(other, s.path_of(key));
        assert_eq!(s.paths_for(key), Vec::<PathBuf>::new());
        s.write_chunks_at(
            &other,
            key,
            std::iter::once("theirs"),
            &AtomicBool::new(false),
            &Origin::default(),
        )
        .unwrap();
        assert_eq!(s.paths_for(key), vec![other.clone()]);
        s.write(key, "mine").unwrap();
        assert_eq!(s.paths_for(key), vec![s.path_of(key), other.clone()]);
        s.remove_at(&other);
        assert_eq!(s.paths_for(key), vec![s.path_of(key)]);
        let _ = std::fs::remove_dir_all(s.root());
    }

    #[test]
    fn a_missing_directory_lists_nothing() {
        let s = store("missing");
        assert_eq!(s.untitled_ids("/w"), Vec::<String>::new());
        assert!(s.read(BackupKey::File("/w/a")).is_none());
    }
}
