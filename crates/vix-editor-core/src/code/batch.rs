//! Many edits, one parse. Every edit parses the text again, so a command that
//! makes one per line (indenting a selection, undoing that) would parse a
//! file once for each of its lines: seconds for a few thousand. Such a command
//! makes its edits inside [`Code::batched`], which parses once, at its end.

use super::Code;

/// Whether `edit_tree` schedules a reparse immediately or defers it until the end of a multi-edit batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BatchReparse {
    /// Schedule a reparse on every `edit_tree`.
    Immediate,
    /// Defer reparses; no `edit_tree` has run yet in this batch.
    Deferred,
    /// Defer reparses; at least one `edit_tree` ran and needs a reparse at batch end.
    Pending,
}

impl Code {
    /// Run `edits`, with one Tree-sitter reparse at the end if any of them
    /// touched the tree. A batch inside another ends with the outer one.
    /// Between the edits the tree is the old one, shifted.
    pub(crate) fn batched<R>(&mut self, edits: impl FnOnce(&mut Self) -> R) -> R {
        if self.batch_reparse != BatchReparse::Immediate {
            return edits(self);
        }
        self.batch_reparse = BatchReparse::Deferred;
        let result = edits(self);
        if std::mem::replace(&mut self.batch_reparse, BatchReparse::Immediate)
            == BatchReparse::Pending
        {
            self.schedule_reparse();
        }
        result
    }
}

#[cfg(test)]
pub(super) mod count {
    //! How many times this thread parsed.
    use std::cell::Cell;

    thread_local!(static PARSES: Cell<usize> = const { Cell::new(0) });

    /// Note one parse.
    pub(in crate::code) fn note() {
        PARSES.set(PARSES.get().saturating_add(1));
    }

    /// The parses since the last call.
    pub(super) fn take() -> usize {
        PARSES.take()
    }
}

#[cfg(test)]
mod tests {
    use super::count;
    use crate::actions::{Indent, Redo, SelectAll, ToggleComment, UnIndent, Undo};
    use crate::code::{Edit, EditBatch, EditKind};
    use crate::editor::Editor;

    fn tree(e: &Editor) -> String {
        let code = e.code_ref();
        code.tree.as_ref().expect("a tree").root_node().to_sexp()
    }

    /// The chaos monkey's hang (seed 51311448136): Tab over a selection of
    /// thousands of lines parsed the file once per line.
    #[test]
    fn a_command_over_many_lines_parses_once() {
        let text = "fn f() {}\n".repeat(50);
        let mut e = Editor::new("rust", &text, Vec::new()).unwrap();
        e.apply(SelectAll);
        let once = |e: &mut Editor, what: &str, act: &dyn Fn(&mut Editor)| {
            let _ = count::take();
            act(e);
            assert_eq!(count::take(), 1, "{what}");
            let now = e.get_content();
            let fresh = Editor::new("rust", &now, Vec::new()).unwrap();
            assert_eq!(tree(e), tree(&fresh), "{what}: the tree is current");
        };
        once(&mut e, "indent", &|e| e.apply(Indent));
        once(&mut e, "undo", &|e| e.apply(Undo));
        once(&mut e, "redo", &|e| e.apply(Redo));
        once(&mut e, "unindent", &|e| e.apply(UnIndent));
        once(&mut e, "comment", &|e| e.apply(ToggleComment));
        once(&mut e, "uncomment", &|e| e.apply(ToggleComment));
        // The same with a caret on every line.
        e.apply(SelectAll);
        e.split_selection_into_lines();
        assert!(e.has_multi_carets());
        once(&mut e, "carets: indent", &|e| e.indent_carets(false));
        once(&mut e, "carets: outdent", &|e| e.indent_carets(true));
        e.apply(SelectAll);
        e.clear_carets();
        once(&mut e, "batch", &|e| {
            let insert = |offset| Edit {
                kind: EditKind::Insert {
                    offset,
                    text: "// x\n".to_string(),
                },
            };
            let mut batch = EditBatch::new();
            batch.edits = vec![insert(0), insert(0), insert(0)];
            e.apply_batch(&batch);
        });
        assert_eq!(e.get_content(), format!("{}{text}", "// x\n".repeat(3)));
    }
}
