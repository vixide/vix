//! Accepting the highlighted completion candidate: its edit and its additional
//! edits as one undo step, and a snippet item's tabstop session.

use super::completion_edits;
use crate::app::{App, apply_edits_to_text};
use crate::geo::Geo;
use crate::lsp_core::Encoding;

impl App {
    /// Accept the highlighted candidate: replace its range (or the typed
    /// word) with its text and apply its additional edits, as one undo step.
    /// A snippet item (`insertTextFormat` 2, T613) inserts its body with the
    /// tabstop markers removed and starts a tabstop session over it, so Tab
    /// walks `$1`, `$2`, … then `$0`.
    ///
    /// Completion is single-caret (T622): accepting drops any extra carets
    /// first, since the edit is computed for the primary caret alone.
    pub(in crate::app) fn accept_completion(&mut self) {
        let Some(popup) = self.completion.take() else {
            return;
        };
        let Some(item) = popup.selected_item().cloned() else {
            return;
        };
        let enc = self
            .active_path()
            .map_or(Encoding::Utf16, |p| self.lsp.encoding_for(&p));
        let area = self.layout.editor;
        // Snippet variables resolve from the state before the edit (T802).
        let vars = item.is_snippet().then(|| self.snippet_variables());
        let Some(tab) = self.editor.active_tab_mut() else {
            return;
        };
        if tab.is_image() || tab.read_only {
            return;
        }
        tab.editor.clear_carets();
        // Line breaks take the buffer's ending before anything is counted
        // (T1123).
        let mut item = item;
        item.insert_text = tab.editor.with_line_ending(&item.insert_text).into_owned();
        for (_, text) in &mut item.additional_edits {
            *text = tab.editor.with_line_ending(text).into_owned();
        }
        let snippet = vars
            .as_ref()
            .map(|v| crate::snippet_tool::parse_with_variables(&item.insert_text, v));
        let insert = snippet
            .as_ref()
            .map_or(item.insert_text.as_str(), |p| &p.text);
        let text = tab.editor.get_content();
        let cursor = tab.editor.get_cursor();
        let (edits, caret) = completion_edits(
            tab.editor.code_ref(),
            enc,
            &item,
            insert,
            (popup.anchor, cursor),
        );
        let new = apply_edits_to_text(&text, enc, &edits);
        if new != text {
            tab.editor.set_content(&new);
            tab.dirty = true;
            tab.preview = false;
        }
        tab.editor.set_cursor(caret.min(new.chars().count()));
        tab.editor.focus(&area);
        if let Some(parsed) = snippet {
            // The caret sits just past the inserted text, wherever additional
            // edits moved it, so the snippet's text begins here.
            let base = caret.minus(parsed.text.chars().count());
            self.start_snippet_session(base, &parsed.stops);
        }
    }
}
