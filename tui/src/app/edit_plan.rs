//! The one apply path for every multi-file edit (T923,
//! `crates/vix-edit-plan/spec`).
//!
//! Replace in Files, Structural Replace in Workspace, the editable search
//! results ([`ReplaceReview::edit_plan`](super::ReplaceReview::edit_plan)),
//! language-server workspace edits ([`App::lsp_edit_plan`]) and a coding
//! agent's write (`App::acp_write`) each build a [`EditPlan`];
//! [`App::apply_plan`] carries it out through the file authority and the
//! open buffers, skipping every target whose text changed since the plan was
//! made, and returns one outcome per file. The [`PlanMode`] is the source's
//! policy for open buffers, kept exactly as each flow had it before the plan
//! type existed. Every change a plan makes in [`PlanMode::Review`] or
//! [`PlanMode::Lsp`] is recorded, with what it replaced, in the project's
//! revert journal (T1046, `multi_edit_revert.rs`).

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

use std::path::Path;
use std::sync::Arc;

use vix_authority::Authority;
use vix_edit_plan::{Current, EditPlan, Fingerprint, Outcome, Target, Wrote};
use vix_undo_store::revert_journal::Step;

use super::App;

/// How a plan treats a file that is open in a tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlanMode {
    /// Replace in Files, Structural Replace, editable results: a read-only
    /// tab is refused; a dirty tab is changed in its buffer only and left
    /// dirty; anything else is written in the file's encoding and a clean tab
    /// on it refreshed. Each change is recorded for a revert (T1046).
    Review,
    /// A language server's workspace edit: an open tab is changed in its
    /// buffer and marked dirty; a closed file is rewritten; a read-only tab,
    /// or a closed file under `read_only_paths`, is refused. Each change is
    /// recorded so `lsp.revert_workspace_edit` can undo it.
    Lsp,
    /// A coding agent's write: only the open tab it was proposed for, changed
    /// in its buffer as one edit and marked dirty; nothing goes to disk.
    #[cfg(feature = "ai")]
    Agent,
}

/// Rewrite the file at `path` with `text` in the encoding and byte-order mark
/// it already has (T959). Written in place, not by rename, so a file that is
/// read-only on disk is still refused.
pub(super) fn write_in_file_encoding(
    auth: &dyn Authority,
    path: &Path,
    text: &str,
) -> std::io::Result<()> {
    let existing = auth.read_text_guarded(path, vix_fileops::HARD_MAX_TEXT_BYTES);
    auth.write(path, &vix_fileops::encode_like(existing, text)?)
}

/// The App as a [`Target`]: its tabs over the current authority.
struct AppTarget<'a> {
    /// The App.
    app: &'a mut App,
    /// The open-buffer policy.
    mode: PlanMode,
    /// The file authority.
    auth: Arc<dyn Authority>,
    /// What each change replaced, for a revert (not in an agent's mode).
    changed: Vec<Step>,
    /// A change whose earlier contents could not be read, so it cannot be
    /// reverted: the file and why.
    unrecordable: Option<(std::path::PathBuf, String)>,
}

impl AppTarget<'_> {
    /// Whether this mode records its changes for a revert.
    fn records(&self) -> bool {
        matches!(self.mode, PlanMode::Review | PlanMode::Lsp)
    }

    /// Record that `path` held `before` (a file about to be replaced or
    /// deleted), or that it could not be read.
    fn record_deleted(&mut self, path: &Path) {
        if !self.records() || !self.auth.exists(path) {
            return;
        }
        match self.auth.read_to_string_guarded(path) {
            Ok(before) => self.changed.push(Step::deleted(path, before)),
            Err(e) => {
                self.unrecordable
                    .get_or_insert_with(|| (path.to_path_buf(), e.to_string()));
            }
        }
    }

    /// The tab open on `path`: by its canonical path in [`PlanMode::Review`]
    /// (as tabs store it), and matching either raw or canonical path
    /// otherwise.
    fn tab_index(&self, path: &Path) -> Option<usize> {
        if self.mode == PlanMode::Review {
            let key = App::canonical_target(path);
            self.app
                .editor
                .tabs
                .iter()
                .position(|t| t.path.as_deref() == Some(key.as_path()))
        } else {
            self.app.lsp_tab_index(path)
        }
    }
}

impl Target for AppTarget<'_> {
    fn current(&mut self, path: &Path) -> Current {
        let tab = self
            .tab_index(path)
            .and_then(|i| self.app.editor.tabs.get(i));
        match self.mode {
            PlanMode::Review => {
                if let Some(tab) = tab {
                    if tab.read_only || tab.is_image() {
                        return Current::ReadOnly;
                    }
                    if tab.dirty {
                        return Current::Text(tab.text());
                    }
                }
                // The write below is by rename, which would replace a file
                // this user may not write (T970).
                if self.auth.is_unwritable(path) {
                    return Current::ReadOnly;
                }
                match self.auth.read_to_string_guarded(path) {
                    Ok(text) => Current::Text(text),
                    Err(_) if !self.auth.exists(path) => Current::Missing,
                    Err(e) => Current::Unreadable(e.to_string()),
                }
            }
            PlanMode::Lsp => match tab {
                // A locked tab, or a closed file that would open locked, is
                // not the server's to change (T963).
                Some(tab) if tab.read_only || tab.is_image() => Current::ReadOnly,
                Some(tab) => Current::Text(tab.editor.get_content()),
                None if self
                    .app
                    .editor
                    .read_only_paths
                    .matches(&App::canonical_target(path)) =>
                {
                    Current::ReadOnly
                }
                // Decoded as the editor decodes it: a byte-order mark is
                // not column 0, and UTF-16 can be edited (T959).
                None => match self.auth.read_to_string_guarded(path) {
                    Ok(text) => Current::Text(text),
                    Err(e) => Current::Unreadable(e.to_string()),
                },
            },
            #[cfg(feature = "ai")]
            PlanMode::Agent => {
                tab.map_or(Current::Missing, |t| Current::Text(t.editor.get_content()))
            }
        }
    }

    fn write(&mut self, path: &Path, before: &str, after: &str) -> Result<Wrote, String> {
        let idx = self.tab_index(path);
        match self.mode {
            PlanMode::Review => {
                let tabs = &mut self.app.editor.tabs;
                let in_buffer = idx
                    .and_then(|i| tabs.get_mut(i))
                    .is_some_and(|tab| tab.dirty);
                if in_buffer && let Some(tab) = idx.and_then(|i| tabs.get_mut(i)) {
                    tab.editor.set_content(after);
                } else {
                    self.auth
                        .write_text_in_file_encoding(path, after)
                        .map_err(|e| e.to_string())?;
                    if let Some(tab) = idx.and_then(|i| tabs.get_mut(i)) {
                        tab.editor.set_content(after);
                        tab.dirty = false;
                        // Vix wrote it: not another program's change (T1119).
                        if let Some(written) = tab.path.clone() {
                            tab.record_disk_version(crate::editor::DiskStamp::capture(&written));
                        }
                    }
                }
                self.changed.push(Step::edited(
                    path,
                    in_buffer,
                    before,
                    Fingerprint::of(after).value(),
                ));
                Ok(if in_buffer {
                    Wrote::Buffer
                } else {
                    Wrote::Disk
                })
            }
            PlanMode::Lsp => {
                if let Some(tab) = idx.and_then(|i| self.app.editor.tabs.get_mut(i)) {
                    let caret = tab.editor.get_cursor().min(after.chars().count());
                    tab.editor.set_content(after);
                    tab.editor.set_cursor(caret);
                    tab.dirty = true;
                    tab.preview = false;
                    self.changed.push(Step::edited(
                        path,
                        true,
                        before,
                        Fingerprint::of(after).value(),
                    ));
                    return Ok(Wrote::Buffer);
                }
                write_in_file_encoding(self.auth.as_ref(), path, after)
                    .map_err(|e| e.to_string())?;
                self.changed.push(Step::edited(
                    path,
                    false,
                    before,
                    Fingerprint::of(after).value(),
                ));
                Ok(Wrote::Disk)
            }
            #[cfg(feature = "ai")]
            PlanMode::Agent => {
                let Some(idx) = idx else {
                    return Err("the file is no longer open".into());
                };
                self.app
                    .apply_ai_replace(idx, super::AiTarget::Whole, after);
                Ok(Wrote::Buffer)
            }
        }
    }

    fn exists(&mut self, path: &Path) -> bool {
        self.tab_index(path).is_some() || self.auth.exists(path)
    }

    fn create(&mut self, path: &Path, text: &str) -> Result<(), String> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            self.auth.create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        // An overwritten file is recorded as deleted, then created again.
        self.record_deleted(path);
        self.auth
            .write_atomic(path, text.as_bytes())
            .map_err(|e| e.to_string())?;
        if self.records() {
            self.changed
                .push(Step::created(path, Fingerprint::of(text).value()));
        }
        Ok(())
    }

    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), String> {
        self.record_deleted(to);
        self.auth.rename(from, to).map_err(|e| e.to_string())?;
        if self.records() {
            self.changed.push(Step::renamed(from, to));
        }
        if let Some(tab) = self
            .tab_index(from)
            .and_then(|i| self.app.editor.tabs.get_mut(i))
        {
            tab.path = Some(to.to_path_buf());
        }
        Ok(())
    }

    fn remove(&mut self, path: &Path) -> Result<(), String> {
        self.record_deleted(path);
        self.auth.remove_file(path).map_err(|e| e.to_string())
    }
}

impl App {
    /// Apply `plan` with the open-buffer policy `mode`: every write goes
    /// through the current authority (or into an open buffer), a target whose
    /// text is no longer the text the plan was made from is skipped, and the
    /// outcome has one entry per operation. Outside an agent's mode, what
    /// the plan changed becomes the project's last multi-file change, for
    /// `lsp.revert_workspace_edit` (T1046); it is also returned.
    pub(super) fn apply_plan(&mut self, plan: &EditPlan, mode: PlanMode) -> (Outcome, Vec<Step>) {
        self.apply_plan_after(plan, mode, Vec::new())
    }

    /// [`App::apply_plan`] after `done`: steps a flow already carried out
    /// on its own (the renames an explorer move or Edit Directory made
    /// before their links were updated, T1044). When the plan changes
    /// something they are recorded ahead of its changes, so one revert
    /// undoes both; the returned steps are the plan's own.
    pub(super) fn apply_plan_after(
        &mut self,
        plan: &EditPlan,
        mode: PlanMode,
        done: Vec<Step>,
    ) -> (Outcome, Vec<Step>) {
        let mut target = AppTarget {
            app: self,
            mode,
            auth: crate::authority::current(),
            changed: Vec::new(),
            unrecordable: None,
        };
        let outcome = vix_edit_plan::apply(plan, &mut target);
        let records = target.records();
        let (changed, unrecordable) = (target.changed, target.unrecordable);
        if records && !changed.is_empty() {
            let mut steps = done;
            steps.extend(changed.iter().cloned());
            self.record_multi_edit(steps, unrecordable);
        }
        (outcome, changed)
    }
}

#[cfg(test)]
mod tests;
