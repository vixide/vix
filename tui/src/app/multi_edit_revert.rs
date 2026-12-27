//! Revert Last Multi-File Edit for every multi-file change, after a restart
//! too (T1046; `crates/vix-undo-store/spec` § Revert journal,
//! `crates/vix-lsp/spec` § Workspace edits).
//!
//! [`App::apply_plan`] records what each edit plan changed (Replace in
//! Files, Structural Replace in Workspace, the editable search results, a
//! language server's workspace edit) through [`App::record_multi_edit`]: the
//! journal is kept in memory and in the project's revert journal under Vix's
//! state directory, owner-only and capped. [`App::revert_workspace_edit`]
//! (`lsp.revert_workspace_edit`) reads it, from memory or, after a restart,
//! from that file, and puts every file back only when none changed since the
//! edit: otherwise nothing is reverted, each changed file is named, and the
//! journal stays for another try.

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

use std::path::{Path, PathBuf};

use vix_edit_plan::Fingerprint;
use vix_undo_store::revert_journal::{Journal, JournalError, JournalStore, Step};

use super::App;

/// The App's last multi-file change and where its journal is kept.
#[derive(Debug, Default)]
pub(crate) struct RevertState {
    /// The last change of this session, also kept on disk.
    last: Option<Journal>,
    /// The journal store's directory; `None` is Vix's state directory
    /// (tests point it elsewhere).
    pub(crate) dir: Option<PathBuf>,
    /// The journal's cap in bytes; `None` is the store's default.
    pub(crate) cap: Option<usize>,
}

/// Why a file cannot be put back now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Conflict {
    /// Its text is not what the edit left there.
    Changed,
    /// It is open read-only, protected, or not writable.
    Locked,
    /// It is gone.
    Missing,
    /// A file is already at the path it would be put back at.
    Exists,
}

impl Conflict {
    /// The reason, as Messages says it.
    fn reason(self) -> String {
        match self {
            Self::Changed => t!("msg.multi_edit_reason_changed"),
            Self::Locked => t!("msg.multi_edit_reason_locked"),
            Self::Missing => t!("msg.multi_edit_reason_missing"),
            Self::Exists => t!("msg.multi_edit_reason_exists"),
        }
        .to_string()
    }
}

/// A path as the checks before a revert see it once the later steps are
/// undone.
#[derive(Clone, Debug)]
enum Slot {
    /// No file is there.
    Absent,
    /// A file is there: the one now at `at`, holding the text whose
    /// fingerprint is `text` when a later step restores it (else what the
    /// file holds now).
    Present {
        /// Where that file is now.
        at: PathBuf,
        /// The fingerprint a later step restores, if one does.
        text: Option<u64>,
    },
}

/// The files as the steps after the one being checked will have left them,
/// by the path they will be at.
#[derive(Default)]
struct Expected {
    /// The paths a later step changes, the latest last.
    slots: Vec<(PathBuf, Slot)>,
}

impl Expected {
    /// What a later step leaves at `path`, if one touches it.
    fn get(&self, path: &Path) -> Option<&Slot> {
        self.slots
            .iter()
            .rev()
            .find(|(p, _)| p == path)
            .map(|(_, s)| s)
    }

    /// Record that the revert leaves `slot` at `path`.
    fn set(&mut self, path: &Path, slot: Slot) {
        self.slots.push((path.to_path_buf(), slot));
    }
}

impl App {
    /// The revert journal store: the test override, else Vix's state
    /// directory.
    fn revert_store(&self) -> Option<JournalStore> {
        let store = self
            .multi_edit
            .dir
            .clone()
            .map(JournalStore::at)
            .or_else(JournalStore::default_location)?;
        Some(match self.multi_edit.cap {
            Some(cap) => store.with_cap(cap),
            None => store,
        })
    }

    /// Record `steps`, what an edit plan just changed, as this project's last
    /// multi-file change. A change too large for the journal, or one whose
    /// earlier contents could not be read (`unrecordable`), cannot be
    /// reverted: Messages says so and no older change stays revertible in
    /// its place. A journal that cannot be saved is kept for this session
    /// only, and Messages says that too.
    pub(super) fn record_multi_edit(
        &mut self,
        steps: Vec<Step>,
        unrecordable: Option<(PathBuf, String)>,
    ) {
        let project = self.session_key();
        let store = self.revert_store();
        self.multi_edit.last = None;
        if let Some((path, error)) = unrecordable {
            if let Some(store) = &store {
                store.clear(&project);
            }
            let path = self.edit_display(&path);
            self.messages
                .warn(t!("msg.multi_edit_unrecordable", path = path, error = error).to_string());
            return;
        }
        let journal = Journal::new(project, steps);
        match store.map(|s| s.save(&journal)) {
            Some(Err(JournalError::TooLarge { cap, .. })) => {
                let mib = cap.checked_div(1_048_576).unwrap_or_default();
                self.messages
                    .warn(t!("msg.multi_edit_too_large", mib = mib).to_string());
                return;
            }
            Some(Err(e)) => self
                .messages
                .warn(t!("msg.multi_edit_not_saved", error = e.to_string()).to_string()),
            Some(Ok(())) | None => {}
        }
        self.multi_edit.last = Some(journal);
    }

    /// The project's last multi-file change: this session's, else the one
    /// kept on disk (after a restart).
    fn last_multi_edit(&mut self, project: &str) -> Option<Journal> {
        match self.multi_edit.last.take() {
            Some(j) if j.project == project => Some(j),
            _ => self.revert_store().and_then(|s| s.load(project)),
        }
    }

    /// Revert the last multi-file change (`lsp.revert_workspace_edit`), from
    /// this session or, after a restart, from the project's revert journal.
    ///
    /// Every file is checked first. If any changed since the edit (its text
    /// is not what the edit left, it is locked, gone, or its old path is
    /// taken), nothing is reverted: the status line names those files,
    /// Messages gives each reason, and the change stays recorded. Otherwise,
    /// last step first, each buffer gets back its text from before the edit
    /// (pre-existing unsaved work included), unsaved exactly when it differs
    /// from the file (T961); each file on disk its contents, in its encoding;
    /// a created file is deleted, a renamed one renamed back and a deleted
    /// one written again.
    pub(super) fn revert_workspace_edit(&mut self) {
        let project = self.session_key();
        let Some(journal) = self.last_multi_edit(&project) else {
            self.status = t!("status.workspace_edit_revert_none").to_string();
            return;
        };
        let conflicts = self.revert_conflicts(&journal.steps);
        if !conflicts.is_empty() {
            for (path, why) in &conflicts {
                let line = t!(
                    "msg.multi_edit_revert_conflict",
                    path = self.edit_display(path),
                    reason = why.reason()
                );
                self.messages.warn(line.to_string());
            }
            self.status = t!(
                "status.multi_edit_revert_refused",
                files = self.edit_names(conflicts.iter().map(|(p, _)| p.as_path()))
            )
            .to_string();
            self.multi_edit.last = Some(journal);
            return;
        }
        let mut reverted = 0usize;
        let mut failed: Vec<Step> = Vec::new();
        for step in journal.steps.iter().rev() {
            match self.undo_step(step) {
                Ok(()) => reverted = reverted.saturating_add(1),
                Err(error) => {
                    let line = t!(
                        "msg.multi_edit_revert_failed",
                        path = self.edit_display(step.path()),
                        error = error
                    );
                    self.messages.error(line.to_string());
                    failed.push(step.clone());
                }
            }
        }
        self.request_git_refresh();
        let store = self.revert_store();
        if failed.is_empty() {
            if let Some(store) = store {
                store.clear(&project);
            }
            self.status = t!("status.workspace_edit_reverted", n = reverted).to_string();
            return;
        }
        failed.reverse();
        self.status = t!(
            "status.multi_edit_revert_failed",
            n = reverted,
            files = self.edit_names(failed.iter().map(Step::path))
        )
        .to_string();
        let rest = Journal::new(project, failed);
        if let Some(store) = store {
            let _ = store.save(&rest);
        }
        self.multi_edit.last = Some(rest);
    }

    /// The files of `steps` that cannot be put back now, each with why,
    /// checked last step first against the state the later steps leave.
    fn revert_conflicts(&self, steps: &[Step]) -> Vec<(PathBuf, Conflict)> {
        let mut expected = Expected::default();
        let mut out = Vec::new();
        for step in steps.iter().rev() {
            let conflict = match step {
                Step::Edited {
                    path,
                    in_buffer,
                    before,
                    after,
                } => {
                    let found = self.text_conflict(path, *in_buffer, *after, &expected);
                    let at = self.slot_of(path, &expected);
                    let at = match at {
                        Slot::Present { at, .. } => at,
                        Slot::Absent => path.clone(),
                    };
                    let text = Some(Fingerprint::of(before).value());
                    expected.set(path, Slot::Present { at, text });
                    found.map(|c| (path.clone(), c))
                }
                Step::Created { path, after } => {
                    let found = self.text_conflict(path, false, *after, &expected);
                    expected.set(path, Slot::Absent);
                    found.map(|c| (path.clone(), c))
                }
                Step::Renamed { from, to } => {
                    let moving = self.slot_of(to, &expected);
                    let found = if matches!(moving, Slot::Absent) {
                        Some((to.clone(), Conflict::Missing))
                    } else if matches!(self.slot_of(from, &expected), Slot::Present { .. }) {
                        Some((from.clone(), Conflict::Exists))
                    } else {
                        None
                    };
                    expected.set(from, moving);
                    expected.set(to, Slot::Absent);
                    found
                }
                Step::Deleted { path, before } => {
                    let found = matches!(self.slot_of(path, &expected), Slot::Present { .. })
                        .then(|| (path.clone(), Conflict::Exists));
                    let text = Some(Fingerprint::of(before).value());
                    expected.set(
                        path,
                        Slot::Present {
                            at: path.clone(),
                            text,
                        },
                    );
                    found
                }
                _ => None,
            };
            if let Some(found) = conflict
                && !out.iter().any(|(p, _)| *p == found.0)
            {
                out.push(found);
            }
        }
        out.reverse();
        out
    }

    /// What is at `path` when a revert reaches it: what a later step leaves
    /// there, else the file there now (an open tab or the disk).
    fn slot_of(&self, path: &Path, expected: &Expected) -> Slot {
        if let Some(slot) = expected.get(path) {
            return slot.clone();
        }
        if self.lsp_tab_index(path).is_some() || crate::authority::current().exists(path) {
            Slot::Present {
                at: path.to_path_buf(),
                text: None,
            }
        } else {
            Slot::Absent
        }
    }

    /// Why the file that will be at `path` cannot be put back: it is
    /// missing, locked, or its text (a later step's, else the buffer's for a
    /// change `in_buffer` with a tab open, else the file's, and an open tab
    /// must be clean and agree) is not the text whose fingerprint is
    /// `after`.
    fn text_conflict(
        &self,
        path: &Path,
        in_buffer: bool,
        after: u64,
        expected: &Expected,
    ) -> Option<Conflict> {
        let at = match self.slot_of(path, expected) {
            Slot::Absent => return Some(Conflict::Missing),
            Slot::Present { text: Some(fp), .. } => {
                return (fp != after).then_some(Conflict::Changed);
            }
            Slot::Present { at, text: None } => at,
        };
        let path = at.as_path();
        let tab = self
            .lsp_tab_index(path)
            .and_then(|i| self.editor.tabs.get(i));
        if let Some(tab) = tab {
            if tab.read_only || tab.is_image() {
                return Some(Conflict::Locked);
            }
            let same = Fingerprint::of(&tab.text()).value() == after;
            if in_buffer {
                return (!same).then_some(Conflict::Changed);
            }
            if tab.dirty || !same {
                return Some(Conflict::Changed);
            }
        }
        let auth = crate::authority::current();
        if self
            .editor
            .read_only_paths
            .matches(&App::canonical_target(path))
        {
            return Some(Conflict::Locked);
        }
        match auth.read_to_string_guarded(path) {
            Ok(text) if Fingerprint::of(&text).value() == after => {
                auth.is_unwritable(path).then_some(Conflict::Locked)
            }
            Err(_) if !auth.exists(path) => Some(Conflict::Missing),
            Ok(_) | Err(_) => Some(Conflict::Changed),
        }
    }

    /// Undo one checked step.
    fn undo_step(&mut self, step: &Step) -> Result<(), String> {
        let auth = crate::authority::current();
        let idx = self.lsp_tab_index(step.path());
        match step {
            Step::Edited {
                path,
                in_buffer,
                before,
                ..
            } => {
                let tab = idx.and_then(|i| self.editor.tabs.get_mut(i));
                if *in_buffer && let Some(tab) = tab {
                    let caret = tab.editor.get_cursor().min(before.chars().count());
                    tab.editor.set_content(before);
                    tab.editor.set_cursor(caret);
                    // Unsaved means "differs from the file" now (T961).
                    tab.dirty = !auth
                        .read_to_string_guarded(path)
                        .is_ok_and(|disk| disk == *before);
                    return Ok(());
                }
                super::edit_plan::write_in_file_encoding(auth.as_ref(), path, before)
                    .map_err(|e| e.to_string())?;
                if let Some(tab) = idx.and_then(|i| self.editor.tabs.get_mut(i)) {
                    let caret = tab.editor.get_cursor().min(before.chars().count());
                    tab.editor.set_content(before);
                    tab.editor.set_cursor(caret);
                    tab.dirty = false;
                    tab.base_version = crate::editor::DiskStamp::capture(path);
                    if !matches!(tab.disk_stamp, crate::editor::DiskStamp::Unknown) {
                        tab.record_disk_version(crate::editor::DiskStamp::capture(path));
                    }
                }
            }
            Step::Created { path, .. } => {
                auth.remove_file(path).map_err(|e| e.to_string())?;
                // The tab's text is no longer on disk: it is unsaved now.
                if let Some(tab) = idx.and_then(|i| self.editor.tabs.get_mut(i)) {
                    tab.dirty = true;
                }
            }
            Step::Renamed { from, to } => {
                auth.rename(to, from).map_err(|e| e.to_string())?;
                if let Some(tab) = idx.and_then(|i| self.editor.tabs.get_mut(i)) {
                    tab.path = Some(from.clone());
                }
                // Tabs on files inside a renamed folder follow it back.
                self.relocate_buffers(to, from);
            }
            Step::Deleted { path, before } => {
                if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
                    auth.create_dir_all(dir).map_err(|e| e.to_string())?;
                }
                auth.write_atomic(path, before.as_bytes())
                    .map_err(|e| e.to_string())?;
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
