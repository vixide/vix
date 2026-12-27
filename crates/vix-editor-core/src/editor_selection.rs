//! Growing and dropping the selection from the cursor. A selection set this way
//! is hand-made, so it ends a whole-word occurrence search (T1124).

use super::Editor;
use crate::selection::Selection;

impl Editor {
    /// Clears any active selection.
    pub fn clear_selection(&mut self) {
        self.selection = None;
        self.word_search = None;
    }

    /// Extends or starts a selection from the current cursor to `new_cursor`.
    pub fn extend_selection(&mut self, new_cursor: usize) {
        // If there was already a selection, preserve the anchor (start point)
        // otherwise, use the current cursor as the anchor.
        let anchor = self.selection_anchor();
        self.selection = Some(Selection::from_anchor_and_cursor(anchor, new_cursor));
        self.word_search = None;
    }

    /// Returns the selection anchor position, or the cursor if no selection exists.
    pub fn selection_anchor(&self) -> usize {
        self.selection.as_ref().map_or(self.cursor, |s| {
            if self.cursor == s.start {
                s.end
            } else {
                s.start
            }
        })
    }
}
