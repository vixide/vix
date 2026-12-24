//! The undo side of [`Code`]: transactions, commit, Undo and Redo, and the
//! history the steps go into (`crate::history`). Kept apart from the
//! buffer and syntax code in `code.rs`.

use super::{Code, EditBatch, EditKind, EditState, add_or};
use crate::history::{CaretPos, History, StepCarets};
use crate::selection::Selection;

/// The undo bookkeeping a [`Code`] keeps beside its history.
#[derive(Default)]
pub(super) struct UndoSteps {
    /// Every caret around the transaction being built (T1022).
    carets: StepCarets,
    /// The carets the last Undo or Redo found for its step (T1022).
    restored: Option<Vec<CaretPos>>,
    /// Typed characters joining one undo step (T1025).
    pub(super) typing: super::coalesce::Typing,
}

impl Code {
    /// Begin a new edit transaction, discarding any uncommitted batch.
    pub fn tx(&mut self) {
        self.current_batch = EditBatch::new();
        self.steps.carets = StepCarets::default();
    }

    /// Record the cursor/selection state before the current transaction's edits.
    pub fn set_state_before(&mut self, offset: usize, selection: Option<Selection>) {
        self.current_batch.state_before = Some(EditState { offset, selection });
    }

    /// Record the cursor/selection state after the current transaction's edits.
    pub fn set_state_after(&mut self, offset: usize, selection: Option<Selection>) {
        self.current_batch.state_after = Some(EditState { offset, selection });
    }

    /// Commit the current transaction to history and notify change listeners.
    pub fn commit(&mut self) {
        if !self.current_batch.edits.is_empty() {
            self.notify_changes(&self.current_batch.edits);
            let batch = std::mem::take(&mut self.current_batch);
            let carets = std::mem::take(&mut self.steps.carets);
            let typed =
                (self.edit_log.is_none()).then(|| super::coalesce::Typed::of(&batch, &carets));
            let before = self.history.current();
            self.history.push_with_carets(batch, carets);
            self.join_typing(typed.flatten(), before);
        }
    }

    /// Record every caret before the current transaction's edits, as
    /// `(cursor, anchor)` pairs with the primary first (T1022). Kept only
    /// when there is more than one; Undo puts them all back.
    pub(crate) fn set_carets_before(&mut self, carets: Vec<CaretPos>) {
        self.steps.carets.before = (carets.len() > 1).then_some(carets);
    }

    /// Record every caret after the current transaction's edits (see
    /// [`Code::set_carets_before`]); Redo puts them all back. Kept when
    /// there is more than one, or when there were several before.
    pub(crate) fn set_carets_after(&mut self, carets: Vec<CaretPos>) {
        let keep = carets.len() > 1 || self.steps.carets.before.is_some();
        self.steps.carets.after = keep.then_some(carets);
    }

    /// The carets the last Undo or Redo recorded for its step, taken once:
    /// `None` when the step had one caret on that side.
    pub(crate) fn take_restored_carets(&mut self) -> Option<Vec<CaretPos>> {
        self.steps.restored.take()
    }

    /// Undo the last committed batch, reverting its edits; return the batch if any.
    ///
    /// Does nothing while the edit log is on (the buffer is shared, T692):
    /// remote edits leave this history's offsets stale, so a shared buffer's
    /// undo goes through the collaboration layer's per-participant stack.
    pub fn undo(&mut self) -> Option<EditBatch> {
        if self.edit_log.is_some() {
            return None;
        }
        let left = self.history.current();
        let batch = self.history.undo()?;
        self.steps.restored = self.history.carets_of(left).and_then(|c| c.before.clone());
        self.applying_history = false;

        self.batched(|code| {
            for edit in batch.edits.iter().rev() {
                match edit.kind {
                    EditKind::Insert { offset, ref text } => code.remove_clamped(offset, text),
                    EditKind::Remove { offset, ref text } => {
                        code.insert(offset.min(code.len()), text);
                    }
                }
            }
        });

        self.applying_history = true;
        Some(batch)
    }

    /// Remove `text`'s length of characters at `offset`, as far as there are any.
    fn remove_clamped(&mut self, offset: usize, text: &str) {
        let len = self.len();
        let start = offset.min(len);
        let end = add_or(start, text.chars().count(), usize::MAX).min(len);
        if end > start {
            self.remove(start, end);
        }
    }

    /// Merge every undo state after `seq` into one, so one undo reverts
    /// them together (see [`History::squash_since`]). Refused (`false`)
    /// while the edit log is on, as `undo` is.
    pub fn squash_history_since(&mut self, seq: usize) -> bool {
        if self.edit_log.is_some() {
            return false;
        }
        self.history.squash_since(seq)
    }

    /// Cycle which undo-tree branch `redo` will follow from the current state.
    /// Returns `true` if the current state has more than one branch. See
    /// [`crate::history::History`].
    pub fn switch_undo_branch(&mut self) -> bool {
        self.history.switch_branch()
    }

    /// Make `child` the undo-tree branch the next `redo` follows from the
    /// current state; `false` when it is not a child of the current state.
    pub fn select_redo_branch(&mut self, child: usize) -> bool {
        self.history.select_redo_branch(child)
    }

    /// The undo-tree history, for persisting it (see `crate::undo_store`).
    #[must_use]
    pub fn history(&self) -> &History {
        &self.history
    }

    /// Replace the undo-tree history (restoring a persisted one). The caller must
    /// ensure the buffer content matches the history's current state.
    pub fn set_history(&mut self, history: History) {
        self.history = history;
        self.seal_undo_step();
    }

    /// Redo the next undone batch, reapplying its edits; return the batch if any.
    /// Does nothing while the edit log is on (see [`Code::undo`]).
    pub fn redo(&mut self) -> Option<EditBatch> {
        if self.edit_log.is_some() {
            return None;
        }
        let batch = self.history.redo()?;
        let here = self.history.current();
        self.steps.restored = self.history.carets_of(here).and_then(|c| c.after.clone());
        self.applying_history = false;

        self.batched(|code| {
            for edit in &batch.edits {
                match edit.kind {
                    EditKind::Insert { offset, ref text } => {
                        code.insert(offset.min(code.len()), text);
                    }
                    EditKind::Remove { offset, ref text } => code.remove_clamped(offset, text),
                }
            }
        });

        self.applying_history = true;
        Some(batch)
    }
}
