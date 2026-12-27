//! What a tab knows about its file on disk, and the writes and reloads that
//! keep it true (T713, T1118, T1119).
//!
//! A [`Tab`] carries the [`DiskStamp`] of the file as it was last read or
//! written, and beside it the text of that version (a rope clone, which shares
//! the buffer's chunks). A save compares the file with both: the length and
//! the full modification time, and, when only the time moved, the bytes, so a
//! file that was touched and not changed is not called changed.

use std::io;
use std::path::Path;

use ropey::Rope;
use vix_authority::{FileStat, WriteConflict};
use vix_encoding::TextEncoding;

use super::{
    CodeEditor, DiskStamp, Editor, Flags, Reload, SaveOptions, Tab, is_remote_path,
    normalize_for_save,
};

/// How the file on disk compares with what a [`Tab`] last read or wrote
/// ([`Tab::check_disk`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DiskState {
    /// The tab records no version: conflict checking is off, or it has no file.
    Untracked,
    /// The same length and modification time, or still no file.
    Same,
    /// The time moved and the bytes did not; the new time is now recorded.
    Touched,
    /// Other content, or a file where there was none.
    Changed,
    /// The file the tab read or wrote is not there.
    Missing,
}

/// The private half of what a [`Tab`] knows about its file.
#[derive(Default)]
pub(super) struct Record {
    /// The version last read or written: its stat, text and encoding.
    baseline: Option<(FileStat, Rope, TextEncoding)>,
    /// Set while the file is gone from disk.
    gone: Option<Gone>,
    /// Whether the user was told that an automatic save skips this file.
    told: bool,
    /// A stat already found to hold other bytes, so it is not read again.
    differs: Option<FileStat>,
}

/// What a tab was like when its file went missing.
struct Gone {
    /// It had no unsaved edits.
    was_clean: bool,
    /// Its edit revision then.
    revision: u64,
}

impl Record {
    /// The record of a buffer that holds exactly the file `stamp` describes.
    pub(super) fn new(stamp: DiskStamp, editor: &CodeEditor, encoding: TextEncoding) -> Self {
        let baseline = match stamp {
            DiskStamp::Seen(stat) => Some((stat, editor.code_ref().rope().clone(), encoding)),
            DiskStamp::Unknown | DiskStamp::Missing => None,
        };
        Self {
            baseline,
            gone: None,
            told: false,
            differs: None,
        }
    }
}

impl Tab {
    /// Record that the buffer's text is what the file at `stamp` holds: after
    /// the host read or wrote the file itself. Clears a
    /// [`Tab::is_gone_from_disk`] mark.
    pub fn record_disk_version(&mut self, stamp: DiskStamp) {
        self.disk_stamp = stamp;
        // Unknown means the check is off, which says nothing about the file.
        if !matches!(stamp, DiskStamp::Unknown) {
            self.base_version = stamp;
        }
        self.disk = Record::new(stamp, &self.editor, self.encoding);
    }

    /// Compare the file, whose stat is now `now` (`None`: there is no file),
    /// with the version this tab last read or wrote. A file that was touched
    /// and not changed is read to prove it, and its new time recorded.
    pub fn check_disk(&mut self, now: Option<&FileStat>) -> DiskState {
        let state = self.compare_disk(now);
        if matches!(state, DiskState::Same | DiskState::Touched) {
            self.disk.told = false;
        }
        state
    }

    /// [`Tab::check_disk`] without its bookkeeping.
    fn compare_disk(&mut self, now: Option<&FileStat>) -> DiskState {
        match (self.disk_stamp, now) {
            (DiskStamp::Unknown, _) => DiskState::Untracked,
            (DiskStamp::Missing, None) => DiskState::Same,
            (DiskStamp::Missing, Some(_)) => DiskState::Changed,
            (DiskStamp::Seen(_), None) => DiskState::Missing,
            (DiskStamp::Seen(seen), Some(now)) => {
                if now.kind != seen.kind || now.len != seen.len {
                    DiskState::Changed
                } else if seen.modified.is_some() && seen.modified == now.modified {
                    DiskState::Same
                } else if self.disk.differs != Some(*now) && self.disk_holds_baseline() {
                    self.disk_stamp = DiskStamp::Seen(*now);
                    if let Some((stat, _, _)) = self.disk.baseline.as_mut() {
                        *stat = *now;
                    }
                    DiskState::Touched
                } else {
                    self.disk.differs = Some(*now);
                    DiskState::Changed
                }
            }
        }
    }

    /// Whether the file's bytes are those of the recorded version.
    fn disk_holds_baseline(&self) -> bool {
        let (Some((stat, text, encoding)), Some(path)) = (&self.disk.baseline, &self.path) else {
            return false;
        };
        if DiskStamp::Seen(*stat) != self.disk_stamp {
            return false;
        }
        let limit = stat.len.saturating_add(1);
        let Ok(bytes) = vix_authority::current().read_limited(path, limit) else {
            return false;
        };
        vix_encoding::encode(&text.to_string(), *encoding).is_ok_and(|was| was == bytes)
    }

    /// Mark that the tab's file was deleted or moved away. The buffer may be
    /// the only copy, so it counts as unsaved until the file is back. Returns
    /// whether the mark is new.
    pub fn mark_gone_from_disk(&mut self) -> bool {
        if self.disk.gone.is_some() {
            return false;
        }
        self.disk.gone = Some(Gone {
            was_clean: !self.dirty,
            revision: self.editor.code_ref().revision(),
        });
        self.dirty = true;
        // A preview tab would be replaced by the next preview.
        self.preview = false;
        true
    }

    /// The file is there again: drop the mark, and make a buffer that was
    /// clean and has not been edited since clean again.
    pub fn mark_back_on_disk(&mut self) {
        if let Some(gone) = self.disk.gone.take()
            && gone.was_clean
            && gone.revision == self.editor.code_ref().revision()
        {
            self.dirty = false;
        }
    }

    /// Whether the tab's file is marked deleted or moved away.
    #[must_use]
    pub fn is_gone_from_disk(&self) -> bool {
        self.disk.gone.is_some()
    }

    /// Note that an automatic save is skipping this file. True the first time
    /// since the buffer last matched the disk, so the host says so once.
    pub fn first_skipped_save(&mut self) -> bool {
        !std::mem::replace(&mut self.disk.told, true)
    }
}

impl Editor {
    /// Reload every clean (non-dirty) file-backed buffer from disk, preserving the
    /// cursor where it still fits. Used after an external change to the working
    /// tree (e.g. a git branch switch). Dirty buffers are left untouched so unsaved
    /// edits are never discarded.
    ///
    /// Each file is read through the same guard as [`Editor::open`]
    /// (`vix_fileops::read_text_guarded`, T571/T656): a path a checkout replaced
    /// with a FIFO or device, a file that grew past the size limit, or one that
    /// turned binary is *not* reloaded — its buffer is kept as it was and the
    /// refusal is returned for the host to report. Non-UTF-8 text reloads
    /// lossily and marks the buffer read-only, as on open. A buffer that was
    /// already past the limit (the user confirmed opening it large) keeps that
    /// confirmation: it is re-read under the hard ceiling instead. Other read
    /// errors (the file vanished) skip the buffer silently, as before. A file
    /// that is not reloaded keeps its recorded version, so a save still sees
    /// that it changed (T1118).
    pub fn reload_clean_from_disk_checked(&mut self) -> Reload {
        let mut out = Reload::default();
        let auth = vix_authority::current();
        let check = self.flags.contains(Flags::CHECK_CONFLICTS);
        for tab in &mut self.tabs {
            if tab.dirty || tab.image.is_some() || tab.pdf.is_some() {
                continue;
            }
            let Some(path) = tab.path.clone() else {
                continue;
            };
            // Before the read: a change in between shows as a conflict.
            let stamp = check.then(|| DiskStamp::capture(&path));
            let current = tab.editor.get_content();
            let limit = if current.len() as u64 > self.max_text_bytes {
                vix_fileops::HARD_MAX_TEXT_BYTES
            } else {
                self.max_text_bytes
            };
            // For hot exit (T1122), whether or not the check is on.
            let seen = stamp.unwrap_or_else(|| DiskStamp::capture(&path));
            let (content, lossy) = match auth.read_text_guarded(&path, limit) {
                Ok(read) => {
                    tab.encoding = read.encoding;
                    tab.base_version = seen;
                    (read.text, read.lossy)
                }
                Err(e) => {
                    if let Some(why) = vix_fileops::TextReadError::from_io(&e) {
                        out.refused.push((path, why));
                    }
                    continue;
                }
            };
            if content != current {
                let cursor = tab.editor.get_cursor();
                tab.editor.set_content(&content);
                tab.editor.set_cursor(cursor.min(content.chars().count()));
                tab.dirty = false;
                if lossy {
                    tab.read_only = true;
                }
                out.reloaded += 1;
            }
            if let Some(stamp) = stamp {
                tab.record_disk_version(stamp);
            }
        }
        out
    }

    /// [`Editor::reload_clean_from_disk_checked`], returning only how many
    /// buffers were reloaded. Refusals are still applied (the buffer is kept)
    /// but not reported. Kept for API compatibility; hosts that should tell
    /// the user why a file was not reloaded call the checked variant.
    pub fn reload_clean_from_disk(&mut self) -> usize {
        self.reload_clean_from_disk_checked().reloaded
    }

    /// The stamp to record for `path`: captured only while
    /// [`Flags::CHECK_CONFLICTS`] is on.
    pub(super) fn stamp(&self, path: &Path) -> DiskStamp {
        if self.flags.contains(Flags::CHECK_CONFLICTS) {
            DiskStamp::capture(path)
        } else {
            DiskStamp::Unknown
        }
    }

    /// Whether the file at `path` may be replaced by tab `idx`: the stat the
    /// write must still find (`None`: no file), or a [`WriteConflict`]. A file
    /// the tab is marked as having lost is created again, but only by a save
    /// the user asked for.
    fn version_to_replace(&mut self, idx: usize, path: &Path) -> io::Result<Option<FileStat>> {
        let now = match vix_authority::current().metadata(path) {
            Ok(stat) => Some(stat),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        // A directory in the file's place: the write says what is wrong.
        if now.is_some_and(|s| s.is_dir()) {
            return Ok(now);
        }
        let automatic = self.flags.contains(Flags::AUTOMATIC_SAVE);
        let tab = &mut self.tabs[idx];
        match tab.check_disk(now.as_ref()) {
            DiskState::Untracked | DiskState::Same | DiskState::Touched => Ok(now),
            DiskState::Missing if tab.is_gone_from_disk() && !automatic => Ok(None),
            DiskState::Missing | DiskState::Changed => Err(WriteConflict::error()),
        }
    }

    /// Write tab `idx` to `path`. With `expected` known (and
    /// [`Flags::CHECK_CONFLICTS`] on), only if the file is still the version
    /// the tab recorded: a `WriteConflict` error otherwise, and nothing is
    /// written. With `within`, through the authority's contained writer, so
    /// the file must stay inside that root (T832).
    pub(super) fn write_to_within(
        &mut self,
        idx: usize,
        path: &Path,
        opts: SaveOptions,
        expected: DiskStamp,
        within: Option<&Path>,
    ) -> io::Result<()> {
        // A buffer shared by someone else's Cowork session is saved by that
        // host, never by us: its synthetic path must not become a local file.
        if is_remote_path(path) || self.tabs[idx].path.as_deref().is_some_and(is_remote_path) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "shared buffer: the host saves it",
            ));
        }
        let keep = if self.flags.contains(Flags::AUTOMATIC_SAVE) {
            self.tabs[idx].editor.caret_lines()
        } else {
            Vec::new()
        };
        let ending = self.tabs[idx].editor.new_line();
        let (data, removed, newline) =
            normalize_for_save(&self.tabs[idx].text(), opts, &keep, ending);
        // In the encoding the file was read in (T661). A character that
        // encoding can't hold fails the save, with the `Unmappable` inside the
        // `InvalidData` error, rather than writing a substitute.
        let bytes = vix_encoding::encode(&data, self.tabs[idx].encoding)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let check = self.flags.contains(Flags::CHECK_CONFLICTS) && expected != DiskStamp::Unknown;
        let guard = if check {
            Some(self.version_to_replace(idx, path)?)
        } else {
            None
        };
        // Atomic, crash-safe save: a temp file is flushed and renamed over the
        // target, so a crash or full disk mid-write can't truncate the user's
        // file, and a concurrent reader never sees a half-written buffer.
        let auth = vix_authority::current();
        match (guard, within) {
            (Some(now), None) => auth.write_atomic_if_unchanged(path, &bytes, now.as_ref())?,
            (Some(now), Some(root)) => {
                auth.write_atomic_within_if_unchanged(root, path, &bytes, now.as_ref())?;
            }
            (None, None) => auth.write_atomic(path, &bytes)?,
            (None, Some(root)) => auth.write_atomic_within(root, path, &bytes)?,
        }
        // The buffer becomes what was written (T966), as one undo step. Only
        // after the write: a failed save changes nothing.
        let suffix = if newline { ending } else { "" };
        self.tabs[idx]
            .editor
            .delete_ranges_and_append(&removed, suffix);
        self.tabs[idx].dirty = false;
        self.tabs[idx].preview = false;
        let stamp = self.stamp(path);
        self.tabs[idx].record_disk_version(stamp);
        self.tabs[idx].base_version = stamp.or_capture(path);
        Ok(())
    }
}
