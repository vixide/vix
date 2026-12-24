//! Inlay hints: asking the language server for them, storing them on the
//! active buffer, and the View menu's switch.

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

use std::path::Path;

use super::{App, char_to_lsp_pos, lsp_dap, lsp_pos_to_char};
use crate::geo::Geo;

impl App {
    /// Request inlay hints for the whole document `path` (when display is on).
    pub(super) fn request_inlay_hints(&mut self, path: &Path) {
        if !self.visible.contains(crate::app::Visible::INLAY_HINTS) || !self.lsp.handles(path) {
            return;
        }
        let end = self.last_lsp_position(path);
        self.lsp.request_inlay_hint(path, (0, 0), end);
    }

    /// The last position there is in the active buffer, `path`: rust-analyzer
    /// answers a range that ends past it with an error (T1100).
    fn last_lsp_position(&self, path: &Path) -> (u32, u32) {
        let enc = self.lsp.encoding_for(path);
        self.editor.active_tab().map_or((0, 0), |t| {
            let code = t.editor.code_ref();
            char_to_lsp_pos(code, code.len(), enc)
        })
    }

    /// Store inlay hints on the active buffer, converting each LSP `character`
    /// (encoding units) to a char column within its line.
    pub(super) fn apply_inlay_hints(&mut self, hints: &[(u32, u32, String)]) {
        if !self.visible.contains(crate::app::Visible::INLAY_HINTS) {
            return;
        }
        let Some(t) = self.editor.active_tab_mut() else {
            return;
        };
        let Some(path) = t.path.as_deref() else {
            return;
        };
        let enc = self.lsp.encoding_for(path);
        let converted: Vec<(usize, usize, String)> = {
            let code = t.editor.code_ref();
            hints
                .iter()
                .filter_map(|&(line, character, ref label)| {
                    let line_idx = lsp_dap::lsp_index(line);
                    if line_idx >= code.len_lines() {
                        return None;
                    }
                    let abs = lsp_pos_to_char(code, line, character, enc);
                    let col = abs.minus(code.line_to_char(line_idx));
                    Some((line_idx, col, label.clone()))
                })
                .collect()
        };
        t.editor.set_inlay_hints(converted);
    }

    /// Toggle inlay-hint display: clear them when turning off, refetch when on.
    pub(super) fn toggle_inlay_hints(&mut self) {
        self.visible.toggle(crate::app::Visible::INLAY_HINTS);
        if self.visible.contains(crate::app::Visible::INLAY_HINTS) {
            if let Some(path) = self.active_path() {
                self.request_inlay_hints(&path);
            }
            self.status = t!("status.inlay_on").to_string();
        } else {
            if let Some(t) = self.editor.active_tab_mut() {
                t.editor.set_inlay_hints(Vec::new());
            }
            self.status = t!("status.inlay_off").to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::cov4::{app_at, temp};

    #[test]
    fn hints_are_asked_up_to_the_last_position_of_the_file() {
        for (n, (text, end)) in [
            ("", (0, 0)),
            ("let x = 1;\n", (1, 0)),
            ("let x = 1;\nlet é = 2;", (1, 10)),
        ]
        .into_iter()
        .enumerate()
        {
            let d = temp(&format!("inlay-end-{n}"));
            let file = d.join("a.rs");
            std::fs::write(&file, text).unwrap();
            let mut app = app_at(&d);
            app.open_initial(&file);
            assert_eq!(app.last_lsp_position(&file), end, "{text:?}");
        }
    }
}
