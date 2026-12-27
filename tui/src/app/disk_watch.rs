//! Saving and the disk (T1118): Save All, auto-save, the once-a-second
//! look for files another program changed, and the byte editor's
//! write. What a tab last read or wrote is kept by the editor crate
//! ([`crate::editor::Tab::check_disk`]); this module decides what to do when
//! the file no longer matches.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use std::hash::{DefaultHasher, Hasher as _};
use std::io;
use std::path::{Path, PathBuf};

use super::App;
use crate::editor::{DiskState, Tab};
use crate::geo::Geo as _;

/// A fingerprint of a file's bytes, to see whether they are still the ones the
/// byte editor read or wrote.
pub(super) fn content_hash(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(bytes);
    hasher.finish()
}

impl App {
    /// Detect files changed on disk by another process (a formatter, `git`, a
    /// second editor) and react: clean buffers are reloaded; a buffer with unsaved
    /// edits gets a one-time warning. Throttled to once per second.
    pub fn poll_file_changes(&mut self) {
        if self
            .last_disk_poll
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(1))
        {
            return;
        }
        self.last_disk_poll = Some(std::time::Instant::now());
        self.check_file_changes();
        #[cfg(feature = "ai")]
        self.mcp_take_suggestion(); // T1053
    }

    /// [`App::poll_file_changes`] without its once-a-second throttle: stat
    /// every open file now and react to the ones that changed. For a driver
    /// that changes files itself and wants the reaction at once and the same
    /// every run (the chaos monkey's `--churn`, T831).
    pub fn check_file_changes(&mut self) {
        // Drop the state of files whose tabs closed since the last poll (T830).
        self.prune_closed_file_state();
        // Nothing to poll over a lost connection (each try would wait for
        // `ssh`'s connect timeout); Reconnect resumes it (T713).
        if self.remote_connection_lost() {
            return;
        }

        let mut reload_clean = false;
        let mut dirty_changed: Vec<PathBuf> = Vec::new();
        let mut changed_on_disk: Vec<PathBuf> = Vec::new();
        let mut lost = None;
        let auth = crate::authority::current();
        // One batch for every open file: a single round trip under a remote
        // authority (T717), the same per-file stats locally.
        let watched: Vec<(&PathBuf, bool)> = self
            .editor
            .tabs
            .iter()
            .filter(|tab| tab.image.is_none() && !tab.is_pdf())
            .filter_map(|tab| tab.path.as_ref().map(|p| (p, tab.dirty)))
            .collect();
        let paths: Vec<&std::path::Path> = watched.iter().map(|(p, _)| p.as_path()).collect();
        let stats = auth.metadata_batch(&paths);
        for ((path, dirty), stat) in watched.iter().zip(stats) {
            let stat = match stat {
                Ok(stat) => stat,
                Err(e) if e.kind() == std::io::ErrorKind::NotConnected => {
                    lost = Some(e);
                    break;
                }
                Err(_) => continue,
            };
            let Some(mtime) = stat.modified else {
                continue;
            };
            let previous = self.disk_mtimes.insert((*path).clone(), mtime);
            // Only act on a *change* (the first sighting just records the mtime).
            if previous.is_some_and(|p| p != mtime) {
                changed_on_disk.push((*path).clone());
                if *dirty {
                    dirty_changed.push((*path).clone());
                } else {
                    reload_clean = true;
                }
            }
        }
        if let Some(e) = lost
            && self.note_remote_error(&e)
        {
            return;
        }
        // T623: servers that registered watchers hear about outside edits.
        self.forward_watched_files(changed_on_disk);
        if reload_clean {
            let n = self.reload_clean_buffers();
            if n > 0 {
                self.status = t!("status.reloaded_external", count = n).to_string();
            }
        }
        for path in dirty_changed {
            self.messages
                .warn(t!("msg.external_change_unsaved", path = path.display()).to_string());
        }
    }

    /// Whether a save nobody is asked about (auto-save, Save All) must leave
    /// tab `i` alone, because its file changed or is gone (T1118).
    fn disk_moved(&mut self, i: usize) -> bool {
        let Some(path) = self.editor.tabs.get(i).and_then(|t| t.path.clone()) else {
            return false;
        };
        let now = match crate::authority::current().metadata(&path) {
            // A directory in the file's place: the write says what is wrong.
            Ok(stat) if stat.is_dir() => return false,
            Ok(stat) => Some(stat),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            // The write reports what is wrong.
            Err(_) => return false,
        };
        let Some(tab) = self.editor.tabs.get_mut(i) else {
            return false;
        };
        matches!(
            tab.check_disk(now.as_ref()),
            DiskState::Changed | DiskState::Missing
        )
    }

    /// Say, once, that an automatic save left tab `i`'s file alone.
    pub(super) fn report_skipped_save(&mut self, i: usize) {
        let Some(tab) = self.editor.tabs.get_mut(i) else {
            return;
        };
        if !tab.first_skipped_save() {
            return;
        }
        let path = tab.display_path();
        self.messages
            .warn(t!("msg.auto_save_skipped", path = path).to_string());
    }

    /// Reload every clean buffer whose file changed on disk (after a branch
    /// switch, an external edit, an agenda write), through the same guard an
    /// open uses (T656). A file the guard refuses — now a FIFO or device, past
    /// the size limit, or binary — keeps its buffer and is reported as a
    /// warning, instead of stalling the UI thread on the read. Returns how many
    /// buffers were reloaded.
    pub(super) fn reload_clean_buffers(&mut self) -> usize {
        use crate::fileops::TextReadError;
        let outcome = self.editor.reload_clean_from_disk_checked();
        for (path, why) in outcome.refused {
            let reason = match why {
                TextReadError::NotRegular => t!("msg.open_not_regular"),
                TextReadError::TooLarge => t!("msg.open_too_large"),
                TextReadError::Binary => t!("msg.open_binary"),
            };
            self.messages.warn(
                t!(
                    "msg.reload_refused_path",
                    path = path.display(),
                    error = reason
                )
                .to_string(),
            );
        }
        outcome.reloaded
    }

    /// Periodically save the active dirty, file-backed buffer when auto-save is
    /// enabled (every few seconds). Uses a plain write (no format-on-save churn).
    /// A file that changed or is gone is left alone, and the buffer unsaved.
    pub fn poll_auto_save(&mut self) {
        if self.settings.editor_behavior.auto_save != crate::settings::AutoSave::Interval {
            return;
        }
        if self
            .last_auto_save
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(5))
        {
            return;
        }
        self.last_auto_save = Some(std::time::Instant::now());
        let savable = self
            .editor
            .active_tab()
            .is_some_and(|t| t.dirty && t.path.is_some() && t.image.is_none() && !t.is_remote());
        if !savable {
            return;
        }
        let active = self.editor.active;
        if self.disk_moved(active) {
            self.report_skipped_save(active);
        } else if self.write_active_to_disk_automatically() {
            self.status = t!("status.auto_saved").to_string();
        }
    }

    /// [`App::write_active_to_disk`] for a save the user did not ask for: the
    /// line being typed keeps its trailing blanks (T966).
    pub(super) fn write_active_to_disk_automatically(&mut self) -> bool {
        self.editor
            .flags
            .insert(crate::editor::Flags::AUTOMATIC_SAVE);
        let written = self.write_active_to_disk();
        self.editor
            .flags
            .remove(crate::editor::Flags::AUTOMATIC_SAVE);
        written
    }

    /// The focus-lost auto-save (T628): write every dirty buffer that can be
    /// saved in place, without format-on-save, then return to the tab that was
    /// active. A file that changed or is gone is left alone and said so once; a
    /// failed write stops there and leaves its tab active.
    pub(super) fn auto_save_all(&mut self) {
        let (targets, _skipped) = self.savable_dirty_tabs();
        if targets.is_empty() {
            return;
        }
        let original = self.editor.active;
        let mut saved = 0usize;
        for i in targets {
            if self.disk_moved(i) {
                self.report_skipped_save(i);
                continue;
            }
            self.editor.active = i;
            // A failure stays on that tab, next to its cause, with its own
            // status message — as Save All.
            if !self.write_active_to_disk_automatically() {
                return;
            }
            saved = saved.plus(1);
        }
        self.editor.active = original;
        if saved > 0 {
            self.status = t!("status.auto_saved").to_string();
        }
    }

    /// `file.save_all` (T654): save every dirty, file-backed tab.
    ///
    /// Untitled and scratch buffers (no path), the editable search-results
    /// buffer and directory listing, images, read-only tabs, files this user
    /// can't write, and files that changed or are gone on disk (T1118) are
    /// skipped and named. Saving stops at the first failure, leaving that tab
    /// active so the error is next to its cause; otherwise the original tab is
    /// re-activated. Format on save is not run: it is a per-file
    /// language-server round trip that [`App::save`] owns for the active buffer.
    pub(super) fn save_all(&mut self) {
        let original = self.editor.active;
        let (targets, mut skipped) = self.savable_dirty_tabs();
        let mut saved = 0usize;
        for i in targets {
            if self.disk_moved(i) {
                skipped.push(i);
                continue;
            }
            self.editor.active = i;
            if !self.write_active_to_disk() {
                let path = self.editor.active_tab().map_or_default(Tab::display_path);
                self.status = t!("status.save_all_stopped", count = saved, path = path).to_string();
                return;
            }
            saved = saved.plus(1);
        }
        self.editor.active = original;
        if skipped.is_empty() {
            self.status = t!("status.saved_all", count = saved).to_string();
            return;
        }
        skipped.sort_unstable();
        let names: Vec<String> = skipped
            .iter()
            .filter_map(|&i| self.editor.tabs.get(i))
            .map(|t| {
                t.path
                    .as_deref()
                    .map_or_else(|| t.display_path(), |p| self.root_relative(p))
            })
            .collect();
        self.status = t!(
            "status.saved_all_skipped_names",
            count = saved,
            names = names.join(", ")
        )
        .to_string();
        self.messages.warn(self.status.clone());
    }

    /// The dirty tabs Save All (and focus-lost auto-save, T628) can write in
    /// place, and the dirty tabs it has to skip, by index: untitled buffers,
    /// images, remote and read-only tabs, and files this user can't write.
    fn savable_dirty_tabs(&self) -> (Vec<usize>, Vec<usize>) {
        let wgrep = Path::new(Self::WGREP_RESULTS_PATH);
        let dir_edit = Path::new(Self::DIR_EDIT_PATH);
        self.editor
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.dirty)
            .map(|(i, t)| {
                // A Cowork guest's shared-in tab is saved by its host (Save asks).
                let savable = t
                    .path
                    .as_deref()
                    .is_some_and(|p| p != wgrep && p != dir_edit)
                    && !t.is_image()
                    && !t.is_remote()
                    && !t.read_only
                    && t.fs_access != crate::editor::FsAccess::ReadOnly;
                (i, savable)
            })
            .fold((Vec::new(), Vec::new()), |(mut yes, mut no), (i, ok)| {
                if ok { &mut yes } else { &mut no }.push(i);
                (yes, no)
            })
    }

    /// Write the byte editor's bytes straight to `path` (T571), unless the
    /// file changed since the editor read or wrote it: then nothing is written
    /// and the next save overwrites it (T1118). Returns whether it was written.
    pub(super) fn save_binary_file(&mut self, path: &Path, bytes: &[u8]) -> bool {
        let auth = crate::authority::current();
        if let Some(seen) = self.edit_bytes_seen {
            let limit = crate::fileops::HARD_MAX_TEXT_BYTES.plus(1);
            match auth.read_limited(path, limit) {
                Ok(now) if content_hash(&now) != seen => {
                    self.edit_bytes_seen = Some(content_hash(&now));
                    self.status = t!("msg.byte_save_changed", path = path.display()).to_string();
                    self.messages.warn(self.status.clone());
                    return false;
                }
                Err(e) if e.kind() != io::ErrorKind::NotFound => {
                    self.messages
                        .error(t!("msg.save_failed", error = e).to_string());
                    return false;
                }
                Ok(_) | Err(_) => {}
            }
        }
        match auth.write_atomic(path, bytes) {
            Ok(()) => {
                self.edit_bytes_seen = Some(content_hash(bytes));
                self.status = t!("status.saved", path = path.display()).to_string();
                true
            }
            Err(e) => {
                self.messages
                    .error(t!("msg.save_failed", error = e).to_string());
                false
            }
        }
    }
}

#[cfg(test)]
mod tests;
