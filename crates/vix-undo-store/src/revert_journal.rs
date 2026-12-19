//! The revert journal: the last multi-file change applied in a project, kept
//! so Revert Last Multi-File Edit can undo it, after a restart too (T1046).
//!
//! The App records every edit plan it applies (Replace in Files, Structural
//! Replace in Workspace, the editable search results, a language server's
//! workspace edit) as a [`Journal`]: one [`Step`] per file it changed, with
//! the text the file held before and a fingerprint of what the change left
//! there. A new change replaces the journal; a revert consumes it.
//!
//! The journal of a project lives at `<state>/revert/<hash of the project
//! key>.json` under Vix's state directory (`vix_fileops::state_dir`), with
//! Local History's permissions: the directory is created owner-only (0700 on
//! Unix) and the file is written atomically and owner-only (0600), because it
//! holds file contents. A journal whose JSON is larger than the store's cap
//! ([`MAX_JOURNAL_BYTES`] by default) is not kept, and an older one is
//! removed, so a revert never undoes a change other than the last.
//!
//! Owning spec: `crates/vix-undo-store/spec/index.md` (Revert journal).

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::sha;

/// The largest journal kept, in bytes of its JSON: 16 MiB.
pub const MAX_JOURNAL_BYTES: usize = 16 * 1024 * 1024;

/// The journal format this build writes and reads.
const FORMAT: u32 = 1;

/// One file a multi-file change touched, and how to put it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Step {
    /// A file's text was changed: in an open buffer only, left unsaved
    /// (`in_buffer`), or on disk.
    Edited {
        /// The file.
        path: PathBuf,
        /// The change went to an open buffer only.
        in_buffer: bool,
        /// The text before the change (a buffer's, unsaved work included).
        before: String,
        /// The fingerprint of the text the change left (`vix_edit_plan::Fingerprint`).
        after: u64,
    },
    /// A file was created.
    Created {
        /// The new file.
        path: PathBuf,
        /// The fingerprint of the text it was created with.
        after: u64,
    },
    /// A file was renamed.
    Renamed {
        /// Its path before.
        from: PathBuf,
        /// Its path after.
        to: PathBuf,
    },
    /// A file was deleted (or replaced by a rename or create that
    /// overwrote it).
    Deleted {
        /// The file.
        path: PathBuf,
        /// Its text before.
        before: String,
    },
}

impl Step {
    /// An [`Step::Edited`] step.
    #[must_use]
    pub fn edited(
        path: impl Into<PathBuf>,
        in_buffer: bool,
        before: impl Into<String>,
        after: u64,
    ) -> Self {
        Self::Edited {
            path: path.into(),
            in_buffer,
            before: before.into(),
            after,
        }
    }

    /// A [`Step::Created`] step.
    #[must_use]
    pub fn created(path: impl Into<PathBuf>, after: u64) -> Self {
        Self::Created {
            path: path.into(),
            after,
        }
    }

    /// A [`Step::Renamed`] step.
    #[must_use]
    pub fn renamed(from: impl Into<PathBuf>, to: impl Into<PathBuf>) -> Self {
        Self::Renamed {
            from: from.into(),
            to: to.into(),
        }
    }

    /// A [`Step::Deleted`] step.
    #[must_use]
    pub fn deleted(path: impl Into<PathBuf>, before: impl Into<String>) -> Self {
        Self::Deleted {
            path: path.into(),
            before: before.into(),
        }
    }

    /// The file the step left changed (for a rename, its new path).
    #[must_use]
    pub fn path(&self) -> &Path {
        match self {
            Self::Edited { path, .. } | Self::Created { path, .. } | Self::Deleted { path, .. } => {
                path
            }
            Self::Renamed { to, .. } => to,
        }
    }
}

/// The last multi-file change of one project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Journal {
    /// The format; a journal of another format is ignored.
    format: u32,
    /// The project it belongs to (the App's session key).
    pub project: String,
    /// The steps, in the order they were applied.
    pub steps: Vec<Step>,
}

impl Journal {
    /// A journal of `steps` for `project`.
    #[must_use]
    pub fn new(project: impl Into<String>, steps: Vec<Step>) -> Self {
        Self {
            format: FORMAT,
            project: project.into(),
            steps,
        }
    }
}

/// Why a journal was not kept.
#[derive(Debug)]
#[non_exhaustive]
pub enum JournalError {
    /// Its JSON is larger than the cap; nothing is kept.
    TooLarge {
        /// The size of the journal, in bytes.
        bytes: usize,
        /// The cap, in bytes.
        cap: usize,
    },
    /// Writing it failed.
    Io(std::io::Error),
}

impl fmt::Display for JournalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { bytes, cap } => {
                write!(f, "the change is {bytes} bytes, over the {cap}-byte cap")
            }
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for JournalError {}

impl From<std::io::Error> for JournalError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// Where the journals of all projects are kept.
#[derive(Clone, Debug)]
pub struct JournalStore {
    /// The directory holding one `<hash>.json` per project.
    dir: PathBuf,
    /// The largest journal kept, in bytes of JSON.
    cap: usize,
}

impl JournalStore {
    /// A store in `dir` (tests use a temp directory).
    #[must_use]
    pub fn at(dir: PathBuf) -> Self {
        Self {
            dir,
            cap: MAX_JOURNAL_BYTES,
        }
    }

    /// The store under Vix's state directory (`<state>/revert/`), or `None`
    /// when there is no state directory.
    #[must_use]
    pub fn default_location() -> Option<Self> {
        vix_fileops::state_dir().map(|d| Self::at(d.join("revert")))
    }

    /// The same store with a cap of `cap` bytes.
    #[must_use]
    pub fn with_cap(mut self, cap: usize) -> Self {
        self.cap = cap;
        self
    }

    /// The cap, in bytes.
    #[must_use]
    pub fn cap(&self) -> usize {
        self.cap
    }

    /// The journal file of `project`.
    #[must_use]
    pub fn file_for(&self, project: &str) -> PathBuf {
        self.dir.join(format!("{}.json", sha(project)))
    }

    /// Keep `journal` as its project's last change, replacing any older one.
    ///
    /// # Errors
    /// [`JournalError::TooLarge`] when its JSON is over the cap (the older
    /// journal is removed all the same, so it is never reverted in place of
    /// this one), [`JournalError::Io`] when it cannot be written.
    pub fn save(&self, journal: &Journal) -> Result<(), JournalError> {
        let json = serde_json::to_vec(journal)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        if json.len() > self.cap {
            self.clear(&journal.project);
            return Err(JournalError::TooLarge {
                bytes: json.len(),
                cap: self.cap,
            });
        }
        create_private_dir(&self.dir)?;
        vix_fileops::write_atomic_private(&self.file_for(&journal.project), &json)?;
        Ok(())
    }

    /// The last change kept for `project`, if any. A journal that cannot be
    /// read, is of another format or belongs to another project is none.
    #[must_use]
    pub fn load(&self, project: &str) -> Option<Journal> {
        let bytes = std::fs::read(self.file_for(project)).ok()?;
        let journal: Journal = serde_json::from_slice(&bytes).ok()?;
        (journal.format == FORMAT && journal.project == project).then_some(journal)
    }

    /// Forget `project`'s last change.
    pub fn clear(&self, project: &str) {
        let _ = std::fs::remove_file(self.file_for(project));
    }
}

/// Create `dir` (and its parents) owner-only on Unix.
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(tag: &str) -> JournalStore {
        let dir =
            std::env::temp_dir().join(format!("vix-revert-journal-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        JournalStore::at(dir)
    }

    #[test]
    fn the_cap_is_exact_and_the_error_says_why() {
        assert_eq!(MAX_JOURNAL_BYTES, 16 * 1024 * 1024);
        let j = sample("/p");
        let size = serde_json::to_vec(&j).unwrap().len();
        let s = store("exact-cap").with_cap(size);
        assert!(s.save(&j).is_ok(), "exactly at the cap is kept");
        let err = store("exact-cap-over")
            .with_cap(size - 1)
            .save(&j)
            .unwrap_err();
        assert!(err.to_string().contains("byte cap"), "{err}");
        assert!(JournalStore::default_location().is_some());
    }

    fn sample(project: &str) -> Journal {
        Journal::new(
            project,
            vec![
                Step::edited("/p/a.txt", false, "old a\n", 7),
                Step::edited("/p/b.txt", true, "old b\n", 8),
                Step::created("/p/c.txt", 9),
                Step::renamed("/p/d.txt", "/p/e.txt"),
                Step::deleted("/p/f.txt", "old f\n"),
            ],
        )
    }

    #[test]
    fn a_journal_round_trips_per_project_and_clears() {
        let s = store("round-trip");
        assert_eq!(s.load("/p"), None);
        s.save(&sample("/p")).unwrap();
        s.save(&sample("/q")).unwrap();
        assert_eq!(s.load("/p"), Some(sample("/p")));
        assert_eq!(s.load("/q"), Some(sample("/q")));
        s.clear("/p");
        assert_eq!(s.load("/p"), None);
        assert_eq!(s.load("/q"), Some(sample("/q")));
        assert_eq!(sample("/p").steps[3].path(), Path::new("/p/e.txt"));
        let _ = std::fs::remove_dir_all(&s.dir);
    }

    #[test]
    fn a_journal_over_the_cap_is_not_kept_and_drops_the_older_one() {
        let s = store("cap");
        s.save(&sample("/p")).unwrap();
        let big = Journal::new(
            "/p",
            vec![Step::edited("/p/a.txt", false, "x".repeat(400), 1)],
        );
        let s = s.with_cap(300);
        assert_eq!(s.cap(), 300);
        let err = s.save(&big).unwrap_err();
        assert!(
            matches!(err, JournalError::TooLarge { cap: 300, .. }),
            "{err}"
        );
        assert_eq!(s.load("/p"), None, "the older change is not revertible");
        let _ = std::fs::remove_dir_all(&s.dir);
    }

    #[test]
    fn a_corrupt_or_foreign_journal_is_none() {
        let s = store("corrupt");
        s.save(&sample("/p")).unwrap();
        std::fs::write(s.file_for("/p"), b"{not json").unwrap();
        assert_eq!(s.load("/p"), None);
        let mut other = sample("/p");
        other.format = 99;
        std::fs::write(s.file_for("/p"), serde_json::to_vec(&other).unwrap()).unwrap();
        assert_eq!(s.load("/p"), None);
        let _ = std::fs::remove_dir_all(&s.dir);
    }

    #[cfg(unix)]
    #[test]
    fn the_journal_is_owner_only() {
        use std::os::unix::fs::PermissionsExt as _;
        let s = store("perms");
        s.save(&sample("/p")).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&s.dir), 0o700);
        assert_eq!(mode(&s.file_for("/p")), 0o600);
        let _ = std::fs::remove_dir_all(&s.dir);
    }
}
