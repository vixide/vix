//! Renaming or moving a note rewrites the links to it (T1044).
//!
//! When a Markdown note (or a folder holding notes) is renamed with **File →
//! Rename**, moved with the explorer's cut and paste, or renamed in **Edit
//! Directory**, the wiki links and relative Markdown links that point at it
//! would break. Before (for File → Rename) or right after (for the explorer
//! and Edit Directory, which keep their own conflict, trash and swap
//! handling) the move, Vix finds the links with
//! [`vix_roam::markdown_links`] and, when some need rewriting, shows them in
//! the Replace in Files preview: "Update N links in M files?". Confirming
//! applies one [`EditPlan`] through [`App::apply_plan_after`]: for File →
//! Rename the rename is its first operation; for a move already made, the
//! renames the flow made are recorded ahead of the plan's edits. Either way
//! one **Revert Last Multi-File Edit** undoes the move and the link updates
//! together. Owning specs: `crates/vix-roam/spec/index.md` ("Markdown links")
//! and `crates/vix-fileops/spec/index.md` ("Links follow moved notes").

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

use vix_edit_plan::{EditPlan, FileOp, FileOutcome, Skip};
use vix_roam::markdown_links::{Notes, Relink, apply_edits, is_markdown};
use vix_undo_store::revert_journal::Step;

use super::edit_plan::PlanMode;
use super::file_index::FILE_INDEX_CAP;
use super::replace_guard::{ReplaceReview, ReviewOrigin};
use super::{App, Prompt, PromptKind, ReplaceConfirm, lsp_file_ops};
use crate::authority::WalkOptions;
use crate::geo::Geo;
use crate::lsp_core::file_ops::{FileOp as LspFileOp, FileOpItem};

/// Notes larger than this are not read for links unless open in a tab.
const MAX_NOTE_BYTES: u64 = 2_000_000;

/// The moves a link update follows, carried by its preview.
pub(crate) struct LinkMoves {
    /// Each moved file or folder, from and to: where each one started and
    /// where it ends up.
    moves: Vec<(PathBuf, PathBuf)>,
    /// `None` while the renames are still to be made (File → Rename): they
    /// are the plan's first operations. Otherwise the renames the flow
    /// already made, in order, recorded with the edits for one revert.
    done: Option<Vec<(PathBuf, PathBuf)>>,
}

/// The net move of each name after `steps`, renames made in order: where
/// each name started and where it ended, a temporary name in between (Edit
/// Directory's swaps) dropped, and a name that came back to where it was
/// left out.
pub(crate) fn net_moves(steps: &[(PathBuf, PathBuf)]) -> Vec<(PathBuf, PathBuf)> {
    let mut now: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (from, to) in steps {
        match now.iter_mut().find(|(_, at)| at == from) {
            Some(entry) => entry.1.clone_from(to),
            None => now.push((from.clone(), to.clone())),
        }
    }
    now.retain(|(start, end)| start != end);
    now
}

/// `path` before `moves` were made: the start of the first move whose end
/// is it or a folder holding it.
fn unmoved(path: &Path, moves: &[(PathBuf, PathBuf)]) -> PathBuf {
    for (from, to) in moves {
        if let Ok(rest) = path.strip_prefix(to) {
            return if rest.as_os_str().is_empty() {
                from.clone()
            } else {
                from.join(rest)
            };
        }
    }
    path.to_path_buf()
}

/// Why a rename in a plan did not happen, as Messages says it.
fn skip_reason(skip: &Skip) -> String {
    match skip {
        Skip::Exists => t!("msg.multi_edit_reason_exists").to_string(),
        Skip::Missing => t!("msg.multi_edit_reason_missing").to_string(),
        Skip::Failed(e) | Skip::Unreadable(e) => e.clone(),
        _ => t!("msg.multi_edit_reason_changed").to_string(),
    }
}

impl App {
    /// Open the rename prompt for the active file, seeded with its current name.
    pub(super) fn open_rename_prompt(&mut self) {
        let Some(cur) = self.editor.active_tab().and_then(|t| t.path.clone()) else {
            self.status = t!("status.rename_no_file").to_string();
            return;
        };
        let name = cur
            .file_name()
            .map_or_default(|s| s.to_string_lossy().into_owned());
        self.prompt =
            Some(Prompt::new(PromptKind::Rename, t!("prompt.rename").to_string()).with_input(name));
    }

    /// Rename the active file on disk to `input`. A bare name stays in the same
    /// directory; a value containing `/` is resolved against the workspace root.
    /// Updates the active tab's path and refreshes the explorer and git state.
    pub(super) fn rename_file(&mut self, input: &str) {
        let raw = input.trim();
        if raw.is_empty() {
            return;
        }
        let Some(cur) = self.editor.active_tab().and_then(|t| t.path.clone()) else {
            self.status = t!("status.rename_no_file").to_string();
            return;
        };
        let new_path = if raw.contains('/') {
            self.resolve(raw)
        } else {
            cur.parent()
                .map_or_else(|| PathBuf::from(raw), |d| d.join(raw))
        };
        if new_path == cur {
            return;
        }
        let auth = crate::authority::current();
        // A change of letter case names the same file on macOS and Windows.
        let link = auth
            .symlink_metadata(&new_path)
            .is_ok_and(|m| m.is_symlink());
        let real = |p: &Path| auth.canonicalize(p).ok();
        let same = !link && real(&new_path).is_some_and(|p| Some(p) == real(&cur));
        if !same && (link || auth.exists(&new_path)) {
            self.status = t!("status.rename_exists", name = new_path.display()).to_string();
            return;
        }
        // T623: servers may want to rewrite imports first; the rename itself
        // happens once they answer (or `RENAME_WAIT` runs out).
        let groups = [(
            LspFileOp::Rename,
            vec![FileOpItem::renamed(&cur, &new_path, auth.is_dir(&cur))],
        )];
        if self.ask_servers_before(&groups) {
            self.hold_file_op(lsp_file_ops::FileOpCont::Rename {
                old: cur,
                new: new_path,
            });
            return;
        }
        self.finish_rename(&cur, &new_path);
    }

    /// The rename of `cur` to `new_path`, once language servers have
    /// answered (T623): when Markdown links point at the note, first offer
    /// to update them (T1044), the rename then being the first operation of
    /// the one edit plan; otherwise rename now.
    pub(super) fn finish_rename(&mut self, cur: &Path, new_path: &Path) {
        let moves = vec![(cur.to_path_buf(), new_path.to_path_buf())];
        if !self.offer_link_updates(moves, None) {
            self.rename_now(cur, new_path);
        }
    }

    /// Perform the on-disk rename of `cur` to `new_path`, repoint the tab that
    /// has it open, and tell language servers (T623: `didRenameFiles`).
    fn rename_now(&mut self, cur: &Path, new_path: &Path) {
        let auth = crate::authority::current();
        match auth.rename(cur, new_path) {
            Ok(()) => {
                if let Some(t) = self
                    .editor
                    .tabs
                    .iter_mut()
                    .find(|t| t.path.as_deref() == Some(cur))
                {
                    t.path = Some(new_path.to_path_buf());
                }
                self.after_rename(cur, new_path);
            }
            Err(e) => self.messages.error(
                t!(
                    "msg.rename_failed",
                    old = cur.display(),
                    new = new_path.display(),
                    error = e
                )
                .to_string(),
            ),
        }
    }

    /// What follows a rename of `cur` to `new_path`: language servers are
    /// told, the status line says so, the explorer and git state refresh.
    fn after_rename(&mut self, cur: &Path, new_path: &Path) {
        self.lsp.did_close(cur);
        self.lsp_synced.remove(cur);
        let is_dir = crate::authority::current().is_dir(new_path);
        self.announce_file_ops(&[(
            LspFileOp::Rename,
            vec![FileOpItem::renamed(cur, new_path, is_dir)],
        )]);
        self.status = t!("status.renamed", path = new_path.display()).to_string();
        self.build_file_index();
        self.explorer.rebuild();
        self.request_git_refresh();
    }

    /// Remember that the explorer moved `from` to `to` (both canonical), so
    /// the links to the notes it moved can be offered for update once the
    /// paste ends.
    pub(super) fn note_moved(&mut self, from: &Path, to: &Path) {
        self.moved_notes
            .push((from.to_path_buf(), to.to_path_buf()));
    }

    /// Offer to update the links to what the explorer paste just moved.
    pub(super) fn offer_moved_notes(&mut self) {
        let done = std::mem::take(&mut self.moved_notes);
        if !done.is_empty() {
            self.offer_link_updates(net_moves(&done), Some(done));
        }
    }

    /// Open the link-update preview for `moves` (each a file or folder,
    /// from and to) when Markdown links in the project point at a moved note
    /// (or a moved note's relative links need recomputing). `done` is
    /// `None` when the moves are still to be made, else the renames already
    /// made. Returns whether the preview opened.
    pub(super) fn offer_link_updates(
        &mut self,
        moves: Vec<(PathBuf, PathBuf)>,
        done: Option<Vec<(PathBuf, PathBuf)>>,
    ) -> bool {
        let pending = done.is_none();
        let auth = crate::authority::current();
        let moves: Vec<(PathBuf, PathBuf)> = moves
            .into_iter()
            .map(|(from, to)| (Self::canonical_target(&from), Self::canonical_target(&to)))
            .filter(|(from, to)| {
                let now = if pending { from } else { to };
                is_markdown(from) || is_markdown(to) || auth.is_dir(now)
            })
            .collect();
        if moves.is_empty() || self.replace_confirm.is_some() {
            return false;
        }
        let notes = self.project_notes(&moves, pending);
        let relink = Relink::new(&notes, &moves);
        let mut plan = Vec::new();
        let mut lines = Vec::new();
        let mut total = 0usize;
        let mut review = ReplaceReview::new(
            ReviewOrigin::Links(LinkMoves {
                moves: moves.clone(),
                done,
            }),
            false,
        );
        for file in notes.files() {
            let after = relink.moved(&file);
            let Some(text) = self.note_text(if pending { &file } else { &after }) else {
                continue;
            };
            let edits = relink.edits(&file, &text);
            let Some(new) = apply_edits(&text, &edits) else {
                continue;
            };
            if edits.is_empty() || new == text {
                continue;
            }
            lines.push(format!("{} ({})", self.root_relative(&after), edits.len()));
            review.push(edits.len(), &text);
            total = total.plus(edits.len());
            plan.push((after, new));
        }
        if plan.is_empty() {
            return false;
        }
        self.replace_confirm = Some(ReplaceConfirm {
            plan,
            replaced: total,
            lines,
            scroll: 0,
        });
        self.replace_review = Some(review);
        true
    }

    /// The project's Markdown notes as they were before `moves`: the
    /// workspace walked now (with the file index's rules), each path under a
    /// move's end put back at its start when the moves are already made
    /// (`!pending`), and every moved note itself.
    fn project_notes(&self, moves: &[(PathBuf, PathBuf)], pending: bool) -> Notes {
        let (root, walked) = self.walk_note_files();
        let files = walked
            .into_iter()
            .map(|f| if pending { f } else { unmoved(&f, moves) })
            .chain(moves.iter().map(|(from, _)| from.clone()));
        Notes::new(root, files)
    }

    /// The project root, canonical, and every file under it walked with the
    /// file index's rules, as paths under that canonical root. The notes
    /// views (`notes.rs`, T1043/T1045) walk the project the same way.
    pub(super) fn walk_note_files(&self) -> (PathBuf, Vec<PathBuf>) {
        let auth = crate::authority::current();
        let root = Self::canonical_target(&self.root);
        let walked = auth.walk_files(&self.root, &WalkOptions::file_index(FILE_INDEX_CAP));
        let files = walked
            .into_iter()
            .map(|f| match f.strip_prefix(&self.root) {
                Ok(rest) if root != self.root => root.join(rest),
                _ => f,
            })
            .collect();
        (root, files)
    }

    /// The text a link update of `path` is planned from: an unsaved tab's
    /// buffer, else the file (when not too large). The notes views read
    /// notes the same way.
    pub(super) fn note_text(&self, path: &Path) -> Option<String> {
        if let Some(tab) = self
            .lsp_tab_index(path)
            .and_then(|i| self.editor.tabs.get(i))
            .filter(|t| t.dirty)
        {
            return Some(tab.text());
        }
        let auth = crate::authority::current();
        let meta = auth.metadata(path).ok()?;
        if meta.len > MAX_NOTE_BYTES {
            return None;
        }
        auth.read_to_string_guarded(path).ok()
    }

    /// Apply a confirmed link update: one plan holding the renames still to
    /// be made, then each note's edits; for moves already made, the renames
    /// are recorded ahead of the edits so one revert undoes all of it. A
    /// rename that fails takes back the link edits it would have needed.
    pub(super) fn apply_link_update(&mut self, rc: &ReplaceConfirm, review: &ReplaceReview) {
        let ReviewOrigin::Links(links) = &review.origin else {
            return;
        };
        let pending = links.done.is_none();
        let auth = crate::authority::current();
        if pending && let Some((_, to)) = links.moves.iter().find(|(_, to)| auth.exists(to)) {
            self.status = t!("status.rename_exists", name = to.display()).to_string();
            return;
        }
        let mut plan = EditPlan::new();
        if pending {
            for (from, to) in &links.moves {
                plan.push(FileOp::rename(from.clone(), to.clone(), false));
            }
        }
        for op in review.edit_plan(&rc.plan).ops {
            plan.push(op);
        }
        let done: Vec<Step> = links
            .done
            .iter()
            .flatten()
            .map(|(from, to)| Step::renamed(from, to))
            .collect();
        let (outcome, _) = self.apply_plan_after(&plan, PlanMode::Review, done);
        let renames = if pending { links.moves.len() } else { 0 };
        let failed = outcome
            .files
            .iter()
            .take(renames)
            .zip(&links.moves)
            .find_map(|((_, out), mv)| match out {
                FileOutcome::Skipped(why) => Some((mv, skip_reason(why))),
                _ => None,
            });
        let edited: Vec<_> = outcome.files.iter().skip(renames).cloned().collect();
        if let Some(((from, to), error)) = failed {
            self.messages.error(
                t!(
                    "msg.rename_failed",
                    old = from.display(),
                    new = to.display(),
                    error = error
                )
                .to_string(),
            );
            if edited.iter().any(|(_, out)| out.changed()) {
                self.revert_workspace_edit();
            }
            return;
        }
        if pending {
            for (from, to) in &links.moves {
                self.after_rename(from, to);
            }
        }
        let applied = self.reviewed_outcome(&rc.plan, review, &edited);
        let note = t!(
            "status.links_updated",
            links = applied.replaced(),
            files = applied.files.len()
        )
        .to_string();
        self.messages.info(note.clone());
        self.status = note;
    }

    /// The open preview was answered no (`n`, or Escape when `cancel`).
    /// A link update for a rename still to be made renames without updating
    /// links on `n` and cancels the rename on Escape; one for moves already
    /// made leaves the links as they are.
    pub(super) fn decline_review(&mut self, cancel: bool) {
        let Some(review) = self.replace_review.take() else {
            return;
        };
        let ReviewOrigin::Links(links) = review.origin else {
            return;
        };
        if links.done.is_some() {
            self.status = t!("status.links_left").to_string();
        } else if cancel {
            self.status = t!("status.rename_cancelled").to_string();
        } else {
            for (from, to) in &links.moves {
                self.rename_now(from, to);
            }
        }
    }

    /// The open preview's link update, if it is one.
    fn link_review(&self) -> Option<&LinkMoves> {
        match self.replace_review.as_ref().map(|r| &r.origin) {
            Some(ReviewOrigin::Links(links)) => Some(links),
            _ => None,
        }
    }

    /// The title of the Replace in Files preview `rc`: a replace, or a link
    /// update.
    pub(crate) fn replace_confirm_title(&self, rc: &ReplaceConfirm) -> String {
        if self.link_review().is_some() {
            t!(
                "ui.link_update_title",
                links = rc.replaced,
                files = rc.plan.len()
            )
        } else {
            t!(
                "ui.replace_confirm_title",
                replaced = rc.replaced,
                files = rc.plan.len()
            )
        }
        .to_string()
    }

    /// The key hint of the Replace in Files preview.
    pub(crate) fn replace_confirm_hint(&self) -> String {
        match self.link_review() {
            Some(links) if links.done.is_none() => t!("ui.link_update_hint_rename"),
            Some(_) => t!("ui.link_update_hint"),
            None => t!("ui.replace_confirm_hint"),
        }
        .to_string()
    }
}

mod backlinks;
mod follow;
mod health;

#[cfg(test)]
mod tests;
