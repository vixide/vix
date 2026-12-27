//! The [`Duplicate`] action: copy the selection, or the cursor's line, in place,
//! with the buffer's line ending (T1123).

use super::{Action, add_or, sub_or};
use crate::editor::Editor;

/// Duplicates the selected text or the current line if no selection exists.
///
/// If there is a selection, it duplicates the selected text immediately after it.
/// If there is no selection, it duplicates the entire line under the cursor,
/// preserving the cursor's relative column position.
///
/// With a selection the cursor ends after the copy and the selection is
/// cleared. On a last line with no trailing newline the copy gets a leading
/// newline so it does not join onto the original.
pub struct Duplicate;

impl Action for Duplicate {
    fn apply(&mut self, editor: &mut Editor) {
        // 1. Extract current cursor and selection
        let mut cursor = editor.get_cursor();
        let mut selection = editor.get_selection();
        let code = editor.code_mut();

        code.tx();
        code.set_state_before(cursor, selection);

        if let Some(sel) = &selection {
            // Duplicate selected text (an empty selection duplicates nothing).
            let text = code.slice(sel.start, sel.end);
            let insert_pos = sel.end;
            code.insert(insert_pos, &text);
            cursor = add_or(insert_pos, text.chars().count(), usize::MAX);
            selection = None;
        } else {
            // Duplicate the current line
            let (line_start, line_end) = code.line_boundaries(cursor);
            let line_text = code.slice(line_start, line_end);
            let column = sub_or(cursor, line_start, 0);

            let insert_pos = line_end;
            // When the line ends in a newline, the duplicate goes at the start of
            // the next line. The last line has no trailing newline, so insert a
            // leading newline instead — otherwise the copy joins onto the original.
            let (to_insert, line_base) = if line_text.ends_with('\n') {
                (line_text, insert_pos)
            } else {
                let ending = code.new_line_ending().as_str();
                let base = add_or(insert_pos, ending.chars().count(), usize::MAX);
                (format!("{ending}{line_text}"), base)
            };
            code.insert(insert_pos, &to_insert);

            // Keep cursor on the same relative column in the new line
            let new_line_len = to_insert.trim_matches(['\r', '\n']).chars().count();
            let new_column = column.min(new_line_len);
            cursor = add_or(line_base, new_column, usize::MAX);
        }

        code.set_state_after(cursor, selection);
        code.commit();

        // Update editor state
        editor.set_cursor(cursor);
        editor.set_selection(selection);
        editor.reset_highlight_cache();
    }
}
