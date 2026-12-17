//! Typing into a buffer costs the same at 10,000 lines and at 80,000.

use super::{Class, check};
use vix::editor_core::actions::{Delete, InsertText};
use vix::editor_core::editor::Editor;

/// A plain-text buffer of `lines` lines, the cursor in the middle.
fn buffer(lines: usize) -> Editor {
    let text = "a line of plain text to type into, forty-ish\n".repeat(lines);
    let mut editor = Editor::new("text", &text, Vec::new()).expect("the text grammar loads");
    let middle = text.len() / 2;
    editor.set_cursor(middle);
    editor
}

#[test]
fn typing_does_not_slow_down_as_the_buffer_grows() {
    let verdict = check("typing", Class::Constant, 10_000, |lines| {
        let mut editor = buffer(lines);
        move || {
            for _ in 0..500 {
                editor.apply(InsertText { text: "x".into() });
                editor.apply(Delete);
            }
        }
    });
    if let Err(e) = verdict {
        panic!("{e}");
    }
}
