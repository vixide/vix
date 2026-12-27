//! The modal engine's `p`/`P`: a register put at the cursor as one change,
//! with the cursor placed as Vi places it, CRLF buffers included (T1123).

use crate::app::App;
use crate::editor_core::actions::InsertText;
use crate::geo::Geo;

impl App {
    /// `p`/`P`: read the selected (or unnamed) register and insert it
    /// `count` times (`3p`, T840) relative to the cursor, as one insertion
    /// and so one undo step — see [`vix_modal::operator::paste_plan`] for
    /// the char-wise-vs-line-wise placement rule. A no-op if the register
    /// is empty/unset, or there's no active tab.
    pub(super) fn modal_paste(&mut self, before: bool, count: usize) {
        let value = if let Some(name) = self.modal_active_register.take() {
            self.modal_registers.get(name).cloned()
        } else {
            self.modal_unnamed_text()
                .map(|text| vix_modal::register::RegisterValue {
                    text,
                    kind: self.modal_unnamed_kind,
                })
        };
        let Some(value) = value else {
            return;
        };
        let Some(tab) = self.editor.active_tab_mut() else {
            return;
        };
        let pos = tab.editor.get_cursor();
        let text = tab.editor.get_content();
        let Some((at, content, cursor)) =
            vix_modal::operator::paste_plan_counted(&text, pos, &value, before, count)
        else {
            self.messages.warn(t!("msg.vi_put_too_long").to_string());
            return;
        };
        // The cursor the plan chose counts one char per line break; a CRLF
        // buffer's breaks take two (T1123).
        let ahead: String = content.chars().take(cursor.minus(at)).collect();
        let cursor = at.plus(tab.editor.with_line_ending(&ahead).chars().count());
        tab.editor.set_cursor(at);
        tab.editor.apply(InsertText { text: content });
        tab.editor.set_cursor(cursor);
        // Dot-repeat (T115): p/P is one of the three change kinds the spec
        // names outright.
        self.modal_last_change = self.modal_recording.clone();
        self.modal_last_change_insert.clear();
    }
}
