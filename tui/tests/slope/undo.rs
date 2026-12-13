//! An edit and its undo cost the same after 1,000 edits and after 8,000.
//! The history keeps 1,000 states (`Code::new`), so both sizes are full and
//! every edit prunes; before T999 each prune after an undo walked the whole
//! root-to-current path, about 0.4 ms an edit once the history filled.

use super::{Class, check};
use vix::editor_core::actions::InsertText;
use vix::editor_core::editor::Editor;

/// A small buffer with `edits` separate edits in its history.
fn with_history(edits: usize) -> Editor {
    let mut editor = Editor::new("text", "start\n", Vec::new()).expect("the text grammar loads");
    for i in 0..edits {
        editor.apply(InsertText {
            text: format!("{i} "),
        });
        editor.code_mut().commit();
    }
    editor
}

#[test]
fn an_edit_does_not_slow_down_as_the_history_grows() {
    let verdict = check("undo history", Class::Constant, 1_000, |edits| {
        let mut editor = with_history(edits);
        move || {
            for _ in 0..200 {
                editor.apply(InsertText { text: "y".into() });
                editor.undo();
            }
        }
    });
    if let Err(e) = verdict {
        panic!("{e}");
    }
}
