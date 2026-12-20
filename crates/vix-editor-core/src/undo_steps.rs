//! The editor side of undo steps: every caret goes into a multi-caret
//! step and comes back out on Undo and Redo (T1022), and walking the undo
//! tree to any state. See `crates/vix-editor-core/spec/index.md`
//! (Multiple carets, Undo tree inspection).

use crate::code::{Code, EditState};
use crate::editor::Editor;

/// `a + b`, or the declared `fallback` when the sum does not fit.
fn add_or(a: usize, b: usize, fallback: usize) -> usize {
    a.checked_add(b).unwrap_or(fallback)
}

impl Editor {
    /// Start one undo transaction for an edit at every caret: the primary's
    /// cursor and selection and every caret are recorded as they are now.
    pub(crate) fn begin_caret_step(&mut self) -> &mut Code {
        let (cursor, selection) = (self.get_cursor(), self.get_selection());
        let carets = self.gather();
        let code = self.code_mut();
        code.tx();
        code.set_state_before(cursor, selection);
        code.set_carets_before(carets);
        code
    }

    /// After an Undo or Redo: put back every caret its step recorded, or,
    /// for a one-caret step, drop the extra carets and restore the primary
    /// from `state`. Returns `false` when there was nothing to restore
    /// (no carets recorded and no `state`), the extras already dropped.
    pub(crate) fn restore_step_carets(&mut self, state: Option<EditState>) -> bool {
        if let Some(carets) = self.code_mut().take_restored_carets() {
            self.scatter(carets);
            // A caret is (cursor, anchor), which cannot say that the primary
            // cursor sat inside its selection (after Select All): take the
            // primary's exact selection from `state` when it is the same caret.
            if let Some(state) = state.filter(|s| s.offset == self.get_cursor()) {
                self.set_selection(state.selection);
            }
            return true;
        }
        self.clear_carets();
        let Some(state) = state else {
            return false;
        };
        self.set_cursor(state.offset);
        self.set_selection(state.selection);
        true
    }

    /// Move the buffer to undo-tree state `seq` (see
    /// [`History::nodes`](crate::history::History::nodes)): undo up to the
    /// common ancestor, then redo down `seq`'s branch, so the text and the
    /// history's current state move together. The cursor lands where the last
    /// step's undo or redo puts it.
    ///
    /// Returns `false` and changes nothing when `seq` is not a live state, or
    /// while the edit log is on (a shared buffer, where local undo is off).
    pub fn goto_undo_state(&mut self, seq: usize) -> bool {
        if self.code_ref().is_edit_logging() {
            return false;
        }
        let Some(path) = self.code_ref().history().path_to(seq) else {
            return false;
        };
        while !path.contains(&self.code_ref().history().current()) {
            let before = self.code_ref().history().current();
            self.apply(crate::actions::Undo {});
            if self.code_ref().history().current() == before {
                return false;
            }
        }
        let here = self.code_ref().history().current();
        let Some(pos) = path.iter().position(|&n| n == here) else {
            return false;
        };
        for &next in path.iter().skip(add_or(pos, 1, usize::MAX)) {
            if !self.code_mut().select_redo_branch(next) {
                return false;
            }
            self.apply(crate::actions::Redo {});
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::editor::Editor;

    fn ed(text: &str) -> Editor {
        Editor::new("text", text, Vec::new()).unwrap()
    }

    /// T1022: Undo puts back both carets of a two-caret edit, selections
    /// included, and Redo the carets after it.
    #[test]
    fn undo_and_redo_restore_both_carets_of_a_two_caret_edit() {
        let mut e = ed("foo foo");
        e.add_next_occurrence();
        e.add_next_occurrence();
        let before = e.caret_anchors();
        assert_eq!(before.len(), 2);
        e.multi_insert("x");
        assert_eq!(e.get_content(), "x x");
        let after = e.caret_anchors();
        e.undo();
        assert_eq!(e.get_content(), "foo foo");
        assert_eq!(e.caret_anchors(), before, "both selections come back");
        e.redo();
        assert_eq!(e.get_content(), "x x");
        assert_eq!(e.caret_anchors(), after);
    }

    /// T1022: three bare carets, typed at twice: each Undo steps every
    /// caret back, each Redo forward.
    #[test]
    fn undo_and_redo_restore_three_carets() {
        let mut e = ed("a\nb\nc");
        e.set_cursor(1);
        e.add_caret_below();
        e.add_caret_below();
        assert_eq!(e.caret_count(), 3);
        e.code_mut().set_undo_pause(std::time::Duration::ZERO); // a step per edit (T1025)
        let start = e.caret_anchors();
        e.multi_insert("1");
        let mid = e.caret_anchors();
        e.multi_insert("2");
        let end = e.caret_anchors();
        assert_eq!(e.get_content(), "a12\nb12\nc12");
        e.undo();
        assert_eq!(e.get_content(), "a1\nb1\nc1");
        assert_eq!(e.caret_anchors(), mid);
        e.undo();
        assert_eq!(e.get_content(), "a\nb\nc");
        assert_eq!(e.caret_anchors(), start);
        e.redo();
        e.redo();
        assert_eq!(e.caret_anchors(), end);
    }

    /// A delete that merges two carets into one comes back as two on
    /// Undo and as one on Redo.
    #[test]
    fn undo_splits_carets_a_delete_merged() {
        let mut e = ed("ab");
        e.set_cursor(1);
        e.add_caret_at(2);
        assert_eq!(e.caret_count(), 2);
        let before = e.caret_anchors();
        e.multi_delete(false);
        assert_eq!((e.get_content().as_str(), e.caret_count()), ("", 1));
        e.undo();
        assert_eq!(e.get_content(), "ab");
        assert_eq!(e.caret_anchors(), before);
        e.redo();
        assert_eq!(e.caret_count(), 1);
    }

    /// A one-caret step records no carets: Undo drops carets added since
    /// and restores the primary, as before T1022, and the persisted history
    /// has no `carets` field at all.
    #[test]
    fn one_caret_steps_record_no_carets() {
        let mut e = ed("ab");
        e.set_cursor(2);
        e.multi_insert("c");
        e.add_caret_at(0);
        e.undo();
        assert_eq!((e.get_content().as_str(), e.caret_count()), ("ab", 1));
        assert_eq!(e.get_cursor(), 2);
        let json = serde_json::to_string(e.code_ref().history()).unwrap();
        assert!(!json.contains("carets"), "{json}");
    }

    /// Persisted histories: carets survive a save and load, and a history
    /// written before T1022 (no `carets`) still loads and undoes.
    #[test]
    fn carets_persist_and_old_histories_load() {
        let mut e = ed("foo foo");
        e.add_next_occurrence();
        e.add_next_occurrence();
        let before = e.caret_anchors();
        e.multi_insert("x");
        let json = serde_json::to_string(e.code_ref().history()).unwrap();
        assert!(json.contains("carets"));
        let mut again = ed("x x");
        again
            .code_mut()
            .set_history(serde_json::from_str(&json).unwrap());
        again.undo();
        assert_eq!(again.get_content(), "foo foo");
        assert_eq!(again.caret_anchors(), before);
        let old = json.replace(&format!(",\"carets\":{}", carets_json(&json)), "");
        assert!(!old.contains("carets"));
        let mut old_ed = ed("x x");
        old_ed
            .code_mut()
            .set_history(serde_json::from_str(&old).unwrap());
        old_ed.undo();
        assert_eq!(
            (old_ed.get_content().as_str(), old_ed.caret_count()),
            ("foo foo", 1)
        );
    }

    /// An edit that keeps every caret on its text (trimming trailing white
    /// space) puts all of them back on Undo and Redo, too.
    #[test]
    fn a_buffer_wide_edit_keeps_every_caret_through_undo() {
        let mut e = ed("a  \nb  \nc");
        e.set_cursor(1);
        e.add_caret_at(5);
        let before = e.caret_anchors();
        assert_eq!(before.len(), 2);
        e.delete_ranges_and_append(&[(1, 3), (5, 7)], "");
        assert_eq!(e.get_content(), "a\nb\nc");
        let after = e.caret_anchors();
        e.undo();
        assert_eq!(e.get_content(), "a  \nb  \nc");
        assert_eq!(e.caret_anchors(), before);
        e.redo();
        assert_eq!(e.caret_anchors(), after);
    }

    /// The primary cursor inside its selection (as Select All leaves it)
    /// comes back with the whole selection, not one running from the cursor.
    #[test]
    fn undo_restores_a_selection_around_the_primary_cursor() {
        let mut e = ed("abc def");
        e.set_cursor(6);
        e.add_caret_at(1); // the primary, at 1
        e.set_selection(Some(crate::selection::Selection::new(0, 3)));
        e.multi_insert("x");
        e.undo();
        assert_eq!(e.get_content(), "abc def");
        assert_eq!(e.get_cursor(), 1);
        assert_eq!(e.get_selection().map(|s| (s.start, s.end)), Some((0, 3)));
        assert_eq!(e.caret_count(), 2);
    }

    /// A new multi-caret edit after an Undo starts a branch: Undo of it
    /// puts the carets back, and Redo follows the new branch's carets.
    #[test]
    fn redo_after_a_new_edit_restores_that_edits_carets() {
        let mut e = ed("a\nb\nc");
        e.set_cursor(1);
        e.add_caret_below();
        e.add_caret_below();
        let start = e.caret_anchors();
        e.multi_insert("1");
        e.undo();
        assert_eq!(e.caret_anchors(), start);
        e.multi_insert("22");
        let after = e.caret_anchors();
        assert_eq!(e.get_content(), "a22\nb22\nc22");
        e.undo();
        assert_eq!(
            (e.get_content().as_str(), e.caret_anchors()),
            ("a\nb\nc", start)
        );
        e.redo();
        assert_eq!(
            (e.get_content().as_str(), e.caret_anchors()),
            ("a22\nb22\nc22", after)
        );
    }

    /// The `{...}` value of the one `"carets"` field in `json`.
    fn carets_json(json: &str) -> &str {
        let start = json.find("\"carets\":").unwrap() + "\"carets\":".len();
        let mut depth = 0;
        for (i, ch) in json[start..].char_indices() {
            match ch {
                '{' | '[' => depth += 1,
                '}' | ']' => {
                    depth -= 1;
                    if depth == 0 {
                        return &json[start..=start + i];
                    }
                }
                _ => {}
            }
        }
        panic!("unbalanced carets in {json}");
    }
}
